use std::sync::Arc;

use protocol::attachment::Attachment;
use protocol::capability::approvals::Decision;
use protocol::capability::prompts::Extras;
use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ApprovalId, AttachmentId, ClientDevice, ClientMessageId, Seq, SetupStatus};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{AgentStop, Delivery};
use tokio::sync::mpsc;
use tracing::warn;

use super::super::controls::{Askable, StopDelivery};
use super::super::conversation::Sending;
use super::super::decisions::refusal;
use super::super::record::Admitted;
use super::super::{Command, LiveSession, LiveState, Origin, Stopping};
use super::Outgoing;
use super::after_the_turn::Sendable;
use super::delivery::Handed;
use crate::hub::Hub;

pub(super) enum Asking {
    /// `from` says who wrote it, which the agent is told in its hidden context.
    Prompt {
        prompt: Prompt<Attachment>,
        from: PromptFrom,
    },
    Compact {
        keeping: Option<String>,
    },
}

pub(super) enum Sent {
    Took,
    /// It won't take a prompt while its turn runs, so it took nothing, as [`Delivery::AfterTheTurn`] says.
    AfterTheTurn,
}

pub(crate) async fn run_commands(session: Arc<LiveSession>, mut commands: mpsc::Receiver<Command>) {
    while let Some(command) = commands.recv().await {
        match command {
            Command::Prompt { operation, client_msg_id, prompt, device, unready, reply } => {
                crate::store::operations::Operation::resume(
                    operation,
                    session.handle_prompt(client_msg_id, prompt, device, unready, reply),
                )
                .await;
            }
            Command::Decide { approval_id, decision, reply } => {
                let _ = reply.send(session.handle_decide(approval_id, decision).await);
            }
            Command::Cancel { by, reply } => {
                let _ = reply.send(session.handle_cancel(by).await);
            }
            Command::Compact { operation, client_msg_id, keeping, reply } => {
                crate::store::operations::Operation::resume(
                    operation,
                    session.handle_compact(client_msg_id, keeping, reply),
                )
                .await;
            }
            Command::Goal { change, reply, stopped } => {
                session.hand_over(Outgoing::Goal { change, reply, stopped });
            }
            Command::ReloadToolServer { server, reply } => {
                let _ = reply.send(session.reload_tool_server(&server).await);
            }
            Command::Stop { reply } => {
                let _ = reply.send(session.handle_stop().await.map(drop));
            }
            Command::SendQueued => session.send_queued().await,
            Command::SendTheHubs => session.send_the_hubs().await,
            Command::DeliverMessage { between_turns, reply } => {
                if between_turns {
                    session.send_queued().await;
                } else {
                    session.send_the_hubs().await;
                }
                let _ = reply.send(());
            }
            Command::SendQueuedNow { agent, client_msg_id, reply } => {
                crate::store::operations::Operation::resume(
                    agent,
                    session.send_queued_now(client_msg_id, agent.is_some(), reply),
                )
                .await;
            }
            // What reaches the agent is the delivery task's, after whatever was handed on before it.
            Command::WakeAgent => session.hand_over(Outgoing::WakeAgent),
            Command::TellTheMode => session.hand_over(Outgoing::TellTheMode),
            Command::ReconnectToolServers => session.hand_over(Outgoing::ReconnectToolServers),
            Command::SendAfterTheTurn => session.hand_over(Outgoing::AfterTheTurn),
            Command::End => break,
        }
    }
}

impl LiveSession {
    pub(super) async fn forward(&self, seq: Seq, asking: Asking) -> Result<(), ApiError> {
        match asking {
            Asking::Prompt { prompt, from } => {
                // Only now, after waiting on setup, since the worktree has to be ready for them.
                let placed = self.hub()?.place_attachments(&self.id, &self.workspace_id, &prompt.files).await?;
                let mut prompt = prompt.with_files(placed);
                // The queue and log keep the human-readable line for clients, including older apps.
                if let Some(event) = protocol::worker::reads::follow_prompt(&from) {
                    prompt.text = event.to_string();
                }
                let extras = Extras { context: from.hidden_context(), ..Extras::default() };
                self.send_prompt(Sendable { seq, prompt, extras }).await
            }
            Asking::Compact { keeping } => {
                match self.send_to_agent(|_| Control::Compact { asked: seq, keeping: keeping.clone() }).await? {
                    Sent::Took => Ok(()),
                    Sent::AfterTheTurn => {
                        Err(ApiError::new(ErrorCode::Worker, "the agent won't compact while its turn runs"))
                    }
                }
            }
        }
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

    pub(super) async fn can_be_asked(&self, hub: &Hub) -> Result<(), ApiError> {
        if self.is_closed() {
            return Err(ApiError::new(ErrorCode::Conflict, "this chat is closed"));
        }
        hub.ready_workspace(&self.workspace_id).await.map(drop)
    }

    /// Records the person's prompt, with the hub's record of each file it carries, as [`LiveSession::record_carrying`]
    /// does. The person sent it from `device`.
    pub(super) async fn record_prompt(
        &self,
        hub: &Arc<Hub>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
    ) -> Result<(Seq, Option<Prompt<Attachment>>), ApiError> {
        let id = self.id.clone();
        let asked = prompt.files.clone();
        let prompt = prompt.with_files(hub.blocking(move |store| store.attachments(&id, &asked)).await?);
        let sent = Sending::Sent { device };
        self.record_carrying(hub, client_msg_id, prompt, PromptFrom::Person, sent).await
    }

    /// `None` for the prompt if it had been recorded already. Only a written one names an untitled chat. `sending`
    /// decides what it does to conversation mode, and whether it goes as said out loud.
    pub(in super::super) async fn record_carrying(
        &self,
        hub: &Arc<Hub>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<Attachment>,
        from: PromptFrom,
        sending: Sending<'_>,
    ) -> Result<(Seq, Option<Prompt<Attachment>>), ApiError> {
        self.can_be_asked(hub).await?;
        let written = from.is_written();
        let (event, duplicate, prompt) = {
            let _in_order = self.recording.lock().await;
            // Decided in order with what's recorded, which is all that turns the mode on or off.
            let admitted = sending.admit(&self.state.lock(), prompt);
            let (prompt, interaction) = match admitted {
                Ok(admitted) => admitted,
                Err(refusal) => return self.sent_before(hub, client_msg_id, refusal).await,
            };
            let body = EventBody::UserPrompt { client_msg_id, prompt: prompt.clone(), from };
            let admitted = Admitted { interaction, ..Admitted::default() };
            let (event, duplicate) = self.record_in_order(Origin::Hub, body, None, |_| Ok(admitted)).await?;
            (event, duplicate, prompt)
        };
        if duplicate {
            return Ok((event.seq, None));
        }
        if written {
            hub.title_from_prompt(&self.id, &self.workspace_id, &prompt).await;
        }
        Ok((event.seq, Some(prompt)))
    }

    /// Returns where a request with `client_msg_id` was recorded before, or `refusal` if none was, so a request sent
    /// again gets what the first one got whatever has changed since, and nothing is delivered again.
    async fn sent_before(
        &self,
        hub: &Hub,
        client_msg_id: Option<ClientMessageId>,
        refusal: ApiError,
    ) -> Result<(Seq, Option<Prompt<Attachment>>), ApiError> {
        let Some(client_msg_id) = client_msg_id else { return Err(refusal) };
        let id = self.id.clone();
        let sent = hub.blocking(move |store| store.sent_at(&id, &client_msg_id)).await?;
        sent.map(|seq| (seq, None)).ok_or(refusal)
    }

    /// What never reaches an agent goes in the log, since no agent will say so, but for what its worker is left to say.
    /// Only the delivery task does this, once setup has ended and the worker is connected.
    pub(super) async fn deliver(&self, hub: &Hub, seq: Seq, asking: Asking) -> Handed {
        if self.is_closed() {
            self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: seq }).await;
            return Handed::Settled;
        }
        self.warn_if_setup_failed(hub).await;
        let Err(e) = self.forward(seq, asking).await else { return Handed::Settled };
        if self.left_for_its_worker(hub) {
            return Handed::LeftForItsWorker;
        }
        self.not_delivered(seq, e).await;
        Handed::Settled
    }

    pub(super) async fn not_delivered(&self, seq: Seq, e: ApiError) {
        self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: seq }).await;
        if self.is_closed() {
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

    pub(super) async fn handle_decide(&self, approval_id: ApprovalId, decision: Decision) -> Result<(), ApiError> {
        if approval_id.is_project_change() {
            return self.decide_project(approval_id, decision).await;
        }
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
            if asked_by.is_none() || state.agent.map(|agent| agent.run) != *asked_by {
                return Some(ApiError::new(ErrorCode::Conflict, "the agent that asked has exited"));
            }
            refusal(&request, &decision, state.run_claims())
        };
        let asked_by = self.state.lock().agent.map(|agent| agent.run);
        if self.worker_unreachable() && self.worker_cant_keep_an_answer() {
            let why =
                "the agent's machine can't be reached, and its worker can't be given an answer to keep for when it can";
            return Err(ApiError::new(ErrorCode::Conflict, why));
        }
        self.record_unless(Origin::Hub, resolved, None, refused).await?;
        // Recorded, and kept for the agent once its worker can be reached, if it can't be now.
        if let (true, Some(run)) = (self.worker_unreachable(), asked_by) {
            self.state.lock().kept_answers.insert(approval_id.clone());
            self.hand_over(Outgoing::Answer { approval: approval_id, decision, run });
            return Ok(());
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
    pub(super) async fn handle_cancel(&self, by: protocol::model::StoppedBy) -> Result<(), ApiError> {
        self.stops.send_replace(());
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

    pub(in super::super) async fn handle_stop(&self) -> Result<StopDelivery, ApiError> {
        self.stops.send_replace(());
        self.take_back_what_wasnt_handed_over().await;
        if self.worker_unreachable() {
            self.hold_the_queue().await;
            self.stop_when_reached(Stopping::Stop);
            return Ok(StopDelivery::Deferred);
        }
        self.handle_stop_now().await?;
        Ok(StopDelivery::Done)
    }

    pub(super) fn worker_unreachable(&self) -> bool {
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

    pub(super) async fn handle_stop_now(&self) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let Some(link) = hub.existing_worker(&self.workspace_id) else {
            return Ok(());
        };
        link.call(AgentStop { session_id: self.id.clone() }).await.map(drop)
    }
}
