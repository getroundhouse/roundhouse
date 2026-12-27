use protocol::capability::approvals::Decision;
use protocol::capability::prompts::Extras;
use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ApprovalId, Seq, SetupStatus};
use protocol::worker::{AgentStop, Delivery};
use tracing::warn;

use super::super::controls::Askable;
use super::super::decisions::refusal;
use super::super::{LiveSession, LiveState, Origin, Stopping};
use super::Outgoing;
use super::delivery::Handed;
use crate::hub::Hub;

pub(super) enum Sent {
    Took,
    /// It won't take a prompt while its turn runs, so it took nothing, as [`Delivery::AfterTheTurn`] says.
    AfterTheTurn,
}

impl LiveSession {
    async fn forward(&self, seq: Seq, asking: EventBody) -> Result<(), ApiError> {
        if let EventBody::CompactionAsked { keeping, .. } = asking {
            return match self.send_to_agent(|_| Control::Compact { asked: seq, keeping: keeping.clone() }).await? {
                Sent::Took => Ok(()),
                Sent::AfterTheTurn => {
                    Err(ApiError::new(ErrorCode::Worker, "the agent won't compact while its turn runs"))
                }
            };
        }
        let EventBody::UserPrompt { prompt, from, .. } = asking else {
            return Err(crate::error::internal(format!("event {seq} isn't something the agent is asked")));
        };
        if self.keep_behind_any(seq) {
            return Ok(());
        }
        // Only now, after waiting on setup, since the worktree has to be ready for them.
        let placed = self.hub()?.place_attachments(&self.id, &self.workspace_id, &prompt.files).await?;
        // Its worker can take long enough over the files for the chat to close, which withdraws this.
        if self.closed_since_asked() {
            self.drop_if_untaken(seq).await;
            return Ok(());
        }
        let mut prompt = prompt.with_files(placed);
        // The queue and log keep the human-readable line for clients, including older apps.
        if let Some(event) = protocol::worker::reads::follow_prompt(&from) {
            prompt.text = event.to_string();
        }
        self.send_prompt(seq, |claims| {
            let context = if claims.prompts.hidden_context.is_some() { from.hidden_context() } else { None };
            Control::Prompt { seq, prompt: prompt.clone(), extras: Extras { context, ..Extras::default() } }
        })
        .await
    }

    /// `control` is made for the claims of the run it goes to, which may be a new one the second time.
    pub(super) async fn send_to_agent(&self, control: impl Fn(&Capabilities) -> Control) -> Result<Sent, ApiError> {
        // Twice, because the agent can exit between checking on it and sending to it.
        for _ in 0..2 {
            let link = self.ensure_agent().await?;
            match self.control_as_claimed(&link, &control).await? {
                Delivery::Delivered => return Ok(Sent::Took),
                Delivery::AfterTheTurn => return Ok(Sent::AfterTheTurn),
                Delivery::AgentNotRunning => {}
            }
            let mut state = self.state.lock();
            if state.agent.is_some_and(|agent| agent.link == link.id) {
                state.agent = None;
            }
        }
        Err(ApiError::new(ErrorCode::Worker, "the agent keeps exiting before it can be asked"))
    }

    /// What never reaches an agent goes in the log, since no agent will say so, but for what its worker is left to say.
    /// Only the delivery task does this, once setup has ended and the worker is connected.
    pub(super) async fn deliver(&self, hub: &Hub, seq: Seq) -> Handed {
        if self.closed_since_asked() {
            self.drop_if_untaken(seq).await;
            return Handed::Settled;
        }
        let read = hub.read_page(self.id.clone(), seq, seq).await.and_then(|events| {
            events
                .into_iter()
                .find(|e| e.seq == seq)
                .ok_or_else(|| crate::error::internal(format!("missing event {seq}")))
        });
        let event = match read {
            Ok(event) => event,
            Err(e) => {
                tracing::error!(name: "session.prompt_unread", session_id = %self.id, error = %e, "Couldn't read a prompt back");
                self.drop_if_untaken(seq).await;
                return Handed::Settled;
            }
        };
        self.warn_if_setup_failed(hub).await;
        let Err(e) = self.forward(seq, event.body).await else { return Handed::Settled };
        if self.left_for_its_worker(hub) {
            return Handed::LeftForItsWorker;
        }
        self.not_delivered(seq, e).await;
        Handed::Settled
    }

    pub(super) async fn not_delivered(&self, seq: Seq, e: ApiError) {
        self.drop_if_untaken(seq).await;
        if self.closed_since_asked() {
            return;
        }
        warn!(
            name: "session.request_undelivered",
            session_id = %self.id,
            error = %e,
            "Couldn't deliver what was asked of the agent"
        );
        if self.agent_running() {
            self.record_or_log(
                Origin::Hub,
                EventBody::Notice { level: NoticeLevel::Error, message: e.message, subagent: None },
            )
            .await;
        } else {
            self.record_start_failed(&e).await;
        }
    }

    /// Warns in the chat if the workspace's setup failed, once per session, since every prompt after the first would
    /// say the same.
    pub(super) async fn warn_if_setup_failed(&self, hub: &Hub) {
        if let Ok(workspace) = hub.workspace(&self.workspace_id).await
            && let SetupStatus::Failed { .. } = workspace.setup
            && !self.warned_about_setup.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            self.record_or_log(
                Origin::Hub,
                EventBody::Notice {
                    level: NoticeLevel::Warning,
                    message: "This workspace's setup didn't finish, so the agent may find things missing.".to_string(),
                    subagent: None,
                },
            )
            .await;
        }
    }

    pub(crate) async fn handle_decide(&self, approval_id: ApprovalId, decision: Decision) -> Result<(), ApiError> {
        let slot = self.reserve()?;
        let agent = self.state.lock().agent;
        let order = self.submitting.lock().await;
        if approval_id.is_project_change() {
            return self.decide_project(approval_id, decision).await;
        }
        // Goes at client protocol 8. An earlier client can deny one, and only `ComputerAccess.decide` allows it.
        if approval_id.is_for_computer() {
            if !matches!(decision, Decision::Deny { .. }) {
                let why = "Update Roundhouse on this device to allow this.";
                return Err(ApiError::new(ErrorCode::Unsupported, why));
            }
            let denied = self.deny_computer_request(&approval_id).await;
            return denied.map_err(|refusal| ApiError::new(ErrorCode::Conflict, refusal.to_string()));
        }
        let gone = || ApiError::new(ErrorCode::Conflict, "the agent that asked has exited");
        let run = agent.ok_or_else(gone)?.run;
        let request = self.approval_request(&approval_id).await?;
        // Recorded without what's typed in answer to a secret question, which reaches the agent and nothing else.
        let resolved = EventBody::ApprovalResolved {
            approval_id: approval_id.clone(),
            decision: Some(Box::new(decision.without_secrets(&request))),
            by_setting: false,
        };
        // Whether it's still waiting, and whether the agent that asked can take this decision, are asked as it's
        // recorded, in order with everything recorded before it, since a client can read the request in the log before
        // the session has taken it in. Both are asked before the log says the decision was made.
        let refused = |state: &LiveState| {
            let Some(asked_by) = state.progress.approvals.get(&approval_id) else {
                return Some(ApiError::new(
                    ErrorCode::Conflict,
                    format!("approval {approval_id} isn't waiting for an answer"),
                ));
            };
            if *asked_by != Some(run) || state.agent.map(|agent| agent.run) != Some(run) {
                return Some(gone());
            }
            refusal(&request, &decision, state.run_claims())
        };
        if self.worker_unreachable() && self.worker_cant_keep_an_answer() {
            let why =
                "the agent's machine can't be reached, and its worker can't be given an answer to keep for when it can";
            return Err(ApiError::new(ErrorCode::Conflict, why));
        }
        self.record_unless(Origin::Hub, resolved, None, refused).await?;
        // Recorded, and kept for the agent once its worker can be reached, if it can't be now.
        if self.worker_unreachable() {
            self.state.lock().kept_answers.insert(approval_id.clone());
            self.outgoing.push(Outgoing::Answer { approval: approval_id, decision, run, slot });
            return Ok(());
        }
        drop(order);
        if self.state.lock().agent.map(|a| a.run) != Some(run) {
            return Err(gone());
        }
        self.pass_on(approval_id, decision).await
    }

    /// Passes an answer on to the agent once it's recorded, and says in the log if the agent had gone.
    pub(in super::super) async fn pass_on(&self, approval: ApprovalId, decision: Decision) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let link = hub
            .existing_worker(&self.workspace_id)
            .ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the agent that asked has exited"))?;
        let delivered = match self.askable()? {
            Askable::Claimed(claims) => {
                self.control_claimed(&link, Control::Decide { approval, decision }, &claims).await?
            }
            Askable::NotRunning => Delivery::AgentNotRunning,
        };
        if delivered == Delivery::Delivered {
            return Ok(());
        }
        self.record_or_log(
            Origin::Hub,
            EventBody::Notice {
                level: NoticeLevel::Warning,
                message: "The agent had already exited when this approval was answered.".to_string(),
                subagent: None,
            },
        )
        .await;
        Err(ApiError::new(ErrorCode::Conflict, "the agent has exited"))
    }

    /// Tells the agent to cancel at once if its worker can be reached, and otherwise first thing once it can be. Either
    /// way what the agent hasn't been handed is taken back, so it's never sent. A running setup is stopped only after
    /// that, since its end hands the agent whatever still waits for it.
    pub(crate) async fn cancel(&self, by: protocol::model::StoppedBy) -> Result<(), ApiError> {
        let _only = self.cancelling.try_lock().map_err(|_| super::busy())?;
        self.stops.send_replace(());
        let _order = self.submitting.lock().await;
        {
            let mut state = self.state.lock();
            if state.progress.status.in_turn() {
                state.progress.stopped_by = Some(by);
            }
        }
        self.hold_the_queue().await;
        self.take_back_what_wasnt_handed_over().await;
        if let Ok(hub) = self.hub() {
            hub.cancel_setup(&self.workspace_id);
        }
        if self.worker_unreachable() {
            self.stop_when_reached(Stopping::Cancel);
            return Ok(());
        }
        self.handle_cancel_now().await
    }

    /// The caller holds `handing`, before `configuring` when it needs both, as launching a prompt does.
    pub(in super::super) async fn handle_stop(&self) -> Result<(), ApiError> {
        self.stops.send_replace(());
        self.take_back(None).await;
        if self.worker_unreachable() {
            self.hold_the_queue().await;
            self.stop_when_reached(Stopping::Stop);
            return Ok(());
        }
        self.handle_stop_now().await
    }

    pub(in super::super) fn worker_unreachable(&self) -> bool {
        self.hub().is_ok_and(|hub| hub.is_disconnected(&self.workspace_id))
    }

    /// Only touches a worker that's already up. There's nothing to cancel without one.
    pub(super) async fn handle_cancel_now(&self) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let Some(link) = hub.existing_worker(&self.workspace_id) else {
            return Ok(());
        };
        self.control_agent(&link, Control::Cancel).await.map(drop)
    }

    pub(in super::super) async fn handle_stop_now(&self) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let Some(link) = hub.existing_worker(&self.workspace_id) else {
            return Ok(());
        };
        link.call(AgentStop { session_id: self.id.clone() }).await.map(drop)
    }
}
