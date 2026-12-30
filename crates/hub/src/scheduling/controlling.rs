//! What the chat's agent can be asked besides a prompt or Stop, and whether it can take it.

use hub_scheduling::{Answered, Stream};
use protocol::capability::approvals::{ApprovalMode, Decision};
use protocol::capability::settings::Settings;
use protocol::capability::{Capabilities, Control};
use protocol::client::chat_controls::GoalChange;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ApprovalId, Title};
use protocol::prompt::ModelSelection;
use tokio::sync::oneshot;

use super::controls::Asking;
use super::dispatch::Dispatch;
use super::handle::SchedulerHandle;
use super::link::Link;
use super::{ControlError, SubmitError};
use crate::chat::{goal_control, refusal};
use crate::store::StoreError;
use crate::store::operations::{Operation, Pending, Saved};

/// Each returns once the agent has done what was asked, or with why it hasn't.
impl SchedulerHandle {
    pub(crate) async fn running_chat(&self) -> Result<Option<crate::hub::ChatKey>, super::SubmitError> {
        self.work(|dispatch, _| {
            if dispatch.claims()?.is_none() {
                return Ok(None);
            }
            let chat_id = dispatch.chat.id.clone();
            let workspace_id = dispatch.store.chat_workspace(&chat_id)?;
            Ok(Some(crate::hub::ChatKey { workspace_id, chat_id }))
        })
        .await
    }

    /// An answer for an agent that can't be reached now is saved instead, and goes to it later. One with a secret in it
    /// isn't, since that's never saved, so the approval stays open.
    pub(crate) async fn decide(&self, approval: ApprovalId, decision: Decision) -> Result<(), ControlError> {
        if approval.is_settings_change() {
            return Ok(self.decide_change(approval, decision).await?);
        }
        // Earlier clients can only deny. Grants require ComputerAccess.decide.
        if approval.is_for_computer() {
            if !matches!(decision, Decision::Deny { .. }) {
                let why = "Update Roundhouse on this device to allow this.";
                return Err(ApiError::new(ErrorCode::Unsupported, why).into());
            }
            let denied = self.decide_computer(approval, protocol::computer::Answer::Deny, None).await;
            let denied = denied.map_err(|_| ApiError::new(ErrorCode::Conflict, "This request expired."))?;
            return Ok(denied.map_err(|why| ApiError::new(ErrorCode::Conflict, why.to_string()))?);
        }
        self.ask_agent(move |dispatch, link| dispatch.decision(approval, decision, link)).await
    }

    /// Starts an agent if none is running.
    pub(crate) async fn change_goal(&self, change: GoalChange) -> Result<(), ControlError> {
        let control = goal_control(change)?;
        self.ask_agent(move |dispatch, _| dispatch.goal(control).map(Some)).await
    }

    /// Does nothing if one is running.
    pub(crate) async fn start_agent(&self) -> Result<(), ControlError> {
        self.ask_agent(|dispatch, _| {
            let launch = dispatch.launch()?;
            Ok(launch.map(|launch| Asking { launch: Some(launch), ..Asking::nothing() }))
        })
        .await
    }

    /// `check` says what to change, going by the chat as it is then. A running agent has to take the change first. The
    /// hub saves it at once if there's none, or if the agent can't be reached, and tells that agent later.
    pub(crate) async fn configure(
        &self,
        title: Option<Title>,
        check: impl FnOnce((ModelSelection, ApprovalMode)) -> Result<Settings, ApiError> + Send + 'static,
    ) -> Result<(), ControlError> {
        self.ask_agent(move |dispatch, link| dispatch.configure(title, check, link)).await
    }

    /// Asks something of the agent that's running.
    pub(crate) async fn control(&self, control: Control) -> Result<(), ControlError> {
        self.ask_agent(move |dispatch, _| {
            let claims = dispatch.claims()?.ok_or(ControlError::NotRunning)?;
            if control.allowed(&claims) { Ok(Some(Asking::of_its_run(control))) } else { Err(unsupported()) }
        })
        .await
    }

    /// `read` says what to ask, or `None` if there's nothing left to do.
    async fn ask_agent(
        &self,
        read: impl FnOnce(&mut Dispatch, Option<&Link>) -> Result<Option<Asking>, ControlError> + Send + 'static,
    ) -> Result<(), ControlError> {
        let (answer, answered) = oneshot::channel();
        self.work(move |dispatch, link| {
            match read(dispatch, link) {
                Ok(Some(ask)) => dispatch.hold(ask, answer),
                Ok(None) => drop(answer.send(Ok(()))),
                Err(refused) => drop(answer.send(Err(refused))),
            }
            Ok(())
        })
        .await?;
        answered.await.map_err(|_| SubmitError::Closing)?
    }
}

impl Dispatch {
    fn decision(
        &mut self,
        approval: ApprovalId,
        decision: Decision,
        link: Option<&Link>,
    ) -> Result<Option<Asking>, ControlError> {
        let run = self.chat.read(&self.store)?.run().ok_or(ControlError::Gone)?;
        let (run, claims) = (run.id, run.capabilities.clone());
        let Some(request) = self.store.open_request(&self.chat.id, run, &approval)? else {
            return Err(ApiError::new(ErrorCode::Conflict, "that approval isn't waiting for an answer").into());
        };
        if self.controls.answers(&approval) {
            return Err(ApiError::new(ErrorCode::Conflict, "that approval is already being answered").into());
        }
        if let Some(refused) = refusal(&request, &decision, claims.as_ref()) {
            return Err(refused.into());
        }
        let recorded = decision.without_secrets(&request);
        let secret = recorded != decision;
        if !secret && self.facts_on(link)?.stream != Stream::CaughtUp {
            self.store.answer(&mut self.chat, Answered { run, approval, decision })?;
            return Ok(None);
        }
        let without_secrets = secret.then(|| Control::Decide { approval: approval.clone(), decision: recorded });
        Ok(Some(Asking { without_secrets, ..Asking::of_its_run(Control::Decide { approval, decision }) }))
    }

    fn goal(&mut self, control: Control) -> Result<Asking, ControlError> {
        let agent = self.chat.read(&self.store)?.conversation.agent;
        let claims = match self.claims()? {
            Some(claims) => Some(claims),
            None => self.agents.describe(agent).map(|described| described.capabilities.clone()),
        };
        if !claims.is_some_and(|claims| control.allowed(&claims)) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent doesn't support goals").into());
        }
        Ok(Asking { launch: self.launch()?, ..Asking::of_its_run(control) })
    }

    fn configure(
        &mut self,
        title: Option<Title>,
        check: impl FnOnce((ModelSelection, ApprovalMode)) -> Result<Settings, ApiError>,
        link: Option<&Link>,
    ) -> Result<Option<Asking>, ControlError> {
        let change = check(self.store.chat_settings(&self.chat.id)?)?;
        let chooses = change.model.is_some() || change.effort.is_some() || change.speed.is_some();
        let facts = self.facts_on(link)?;
        // Sending it puts the chat on the settings it was written for.
        if chooses && facts.saved.has_pending() {
            return Err(ApiError::new(ErrorCode::Conflict, "wait for the agent to take the pending prompt").into());
        }
        let connected = facts.stream != Stream::Disconnected;
        let control = Control::Change(change.clone());
        if let Some(claims) = self.claims()? {
            if !control.allowed(&claims) {
                return Err(unsupported());
            }
            if connected {
                let mut ask = Asking { title, operation: Operation::current(), ..Asking::of_its_run(control) };
                if let Some(operation) = &mut ask.operation {
                    self.store.save_control(Saved::Unconfirmed(Pending::Control))?;
                    *operation = operation.confirming(Pending::Control);
                }
                return Ok(Some(ask));
            }
        }
        self.store.configure(&mut self.chat, &change, title.as_ref())?;
        Ok(None)
    }

    /// Of the run that hasn't ended, once it has said them.
    fn claims(&mut self) -> Result<Option<Capabilities>, StoreError> {
        Ok(self.chat.read(&self.store)?.run().and_then(|run| run.capabilities.clone()))
    }

    /// What to start an agent with, or `None` if one is running.
    fn launch(&mut self) -> Result<Option<ModelSelection>, StoreError> {
        if self.chat.read(&self.store)?.run().is_some() {
            return Ok(None);
        }
        Ok(Some(self.store.chat_selection(&self.chat.id)?))
    }
}

fn unsupported() -> ControlError {
    ApiError::new(ErrorCode::Unsupported, "this agent doesn't offer that").into()
}
