use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{AgentControl, Delivery};

use super::{LiveSession, LiveState};
use crate::hub::Hub;
use crate::store::operations::{Operation, Pending, Saved};
use crate::worker_link::WorkerLink;

pub(super) enum StopDelivery {
    Done,
    Deferred,
}

impl LiveState {
    /// Nothing when none is running.
    pub(super) fn run_claims(&self) -> Option<&Capabilities> {
        let run = self.agent?.run;
        self.capabilities.as_ref().filter(|reported| reported.run == run).map(|reported| &*reported.claims)
    }
}

impl LiveSession {
    pub(crate) async fn cancel(&self, by: protocol::model::StoppedBy) -> Result<(), ApiError> {
        let (reply, done) = tokio::sync::oneshot::channel();
        self.command(super::Command::Cancel { by, reply }).await?;
        done.await.map_err(|_| crate::error::internal("the session has stopped"))?
    }

    /// The exit can arrive before the worker answers the stop. A later run after restore must still report
    /// interruptions of its background work.
    pub(super) async fn stop_for_archive(&self) -> Result<(), ApiError> {
        {
            let mut state = self.state.lock();
            state.progress.archive_stop = state.agent.map(|agent| agent.run);
        }
        if let Err(error) = self.handle_stop().await {
            self.state.lock().progress.archive_stop = None;
            return Err(error);
        }
        Ok(())
    }

    /// Closing the chat already claimed the key. Only confirm once the worker has answered or there's no agent.
    pub(super) async fn stop_after_close(&self, hub: &Hub) -> Result<(), ApiError> {
        let delivery = self.handle_stop().await?;
        let Some(op) = Operation::current() else { return Ok(()) };
        if matches!(delivery, StopDelivery::Deferred) && self.agent_running() {
            return Err(ApiError::new(ErrorCode::Worker, Pending::StopAfterClose.message()));
        }
        op.confirming(Pending::StopAfterClose).save_control(hub, Saved::Session(self.id.clone())).await?;
        Ok(())
    }

    /// Its run's claims, or its kind's with none running.
    pub(super) fn available_claims(&self, hub: &Hub) -> Option<Capabilities> {
        self.run_claims().or_else(|| hub.agent(self.agent()).ok().map(|kind| kind.capabilities.clone()))
    }

    pub(super) fn run_claims(&self) -> Option<Capabilities> {
        self.state.lock().run_claims().cloned()
    }

    /// A run says its claims as it launches, so one with none said isn't asked, and with no run current, none is
    /// running.
    pub(super) fn askable(&self) -> Result<Askable, ApiError> {
        if let Some(claims) = self.run_claims() {
            return Ok(Askable::Claimed(Box::new(claims)));
        }
        if self.agent_running() {
            return Err(ApiError::new(ErrorCode::Unsupported, "the agent's run hasn't said what it can do"));
        }
        Ok(Askable::NotRunning)
    }

    pub(super) async fn control_agent(&self, link: &WorkerLink, control: Control) -> Result<Delivery, ApiError> {
        self.control_as_claimed(link, |_| control).await
    }

    /// `control` is made for the claims of the run it goes to.
    pub(super) async fn control_as_claimed(
        &self,
        link: &WorkerLink,
        control: impl FnOnce(&Capabilities) -> Control,
    ) -> Result<Delivery, ApiError> {
        match self.askable()? {
            Askable::Claimed(claims) => self.control_claimed(link, control(&claims), &claims).await,
            Askable::NotRunning => Ok(Delivery::AgentNotRunning),
        }
    }

    pub(super) async fn control_claimed(
        &self,
        link: &WorkerLink,
        control: Control,
        claims: &Capabilities,
    ) -> Result<Delivery, ApiError> {
        link.call(self.checked_control(control, claims)?).await
    }

    pub(super) fn checked_control(&self, control: Control, claims: &Capabilities) -> Result<AgentControl, ApiError> {
        if !control.allowed(claims) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this run does not offer that operation"));
        }
        Ok(AgentControl { session_id: self.id.clone(), control })
    }
}

pub(super) enum Askable {
    Claimed(Box<Capabilities>),
    NotRunning,
}
