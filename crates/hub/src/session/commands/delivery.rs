//! Carries out what the chat hands the agent, such as prompts, answers and stops, on a task for each chat, so
//! waiting for the agent to be reachable holds up nothing else the chat is asked.
//!
//! The line of what's to reach the agent is the log, with the store's queue: a prompt is recorded the moment it's sent,
//! and stays untaken until the agent takes or drops it. What's handed on here is only each one's `seq`, so a prompt
//! dropped meanwhile is skipped.

use std::sync::Arc;

use protocol::capability::approvals::Decision;
use protocol::client::ApiError;
use protocol::event::EventBody;
use protocol::model::{ApprovalId, RunId, Seq};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tracing::{error, warn};

use super::super::{AgentRun, LiveSession, LiveState, Origin, Stopping};
use crate::hub::Hub;

pub(in super::super) enum Outgoing {
    Wake(Wake),
    /// A log range can also come from recovery or from the persistent queue without a client slot.
    Deliver {
        seq: Seq,
        slots: Option<OwnedSemaphorePermit>,
    },
    Goal {
        slot: OwnedSemaphorePermit,
        stopped: tokio::sync::watch::Receiver<()>,
        change: protocol::client::agent::GoalChange,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    Reload {
        slot: OwnedSemaphorePermit,
        server: protocol::capability::setup::ServerName,
        reply: oneshot::Sender<Result<(), ApiError>>,
    },
    /// Starts the agent a restart stopped, as [`LiveSession::start_again`] says.
    StartAgain(OwnedSemaphorePermit, oneshot::Sender<Result<(), ApiError>>),
    /// The answer to an approval the run `run` asked, which was recorded while its worker couldn't be reached.
    Answer {
        slot: OwnedSemaphorePermit,
        approval: ApprovalId,
        decision: Decision,
        run: RunId,
    },
    /// Carries out the close that withdrew every prompt through `through`, as [`LiveSession::carry_out_close`] says.
    CarryOutClose {
        slot: OwnedSemaphorePermit,
        through: Seq,
        stopped: oneshot::Sender<Result<(), ApiError>>,
    },
    /// Resolves once everything handed on before it has been carried out, for a test to look at what that did.
    #[cfg(test)]
    Flush(oneshot::Sender<()>),
}

/// Only these notifications can replace an earlier one. They read current state or a range of the log.
#[derive(PartialEq, Eq)]
pub(in super::super) enum Wake {
    /// Starts the agent, if it's waiting on nothing but a wait, as [`LiveSession::handle_wake_agent`] says.
    Agent,
    /// Tells the run how the person talks with the agent, if that changed.
    TellTheMode,
    /// Asks the run to connect again to each tool server that's due.
    ReconnectToolServers,
    /// Sends what was kept for the turn's end, which has come.
    AfterTheTurn,
    /// Decisions made automatically on this connection. Reconnect handles earlier connections.
    Allowed { agent: AgentRun, first: Seq, through: Seq },
    /// Carries out the stop or cancel kept for when the worker can be reached.
    PendingStop,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Handed {
    /// The agent's run was given it, or the log says why it never will be.
    Settled,
    /// The worker's connection ended with it on its way, so only the worker can say whether its agent has it. It stays
    /// in the line, handed over again once the worker dials back unless the worker says the agent holds it, as
    /// [`LiveSession::take_up_line`] says.
    LeftForItsWorker,
}

pub(crate) async fn run_delivery(session: Arc<LiveSession>) {
    let deliver = async {
        loop {
            match session.outgoing.next().await {
                Outgoing::Deliver { seq, slots: _slots } => session.deliver_recorded(seq).await,
                Outgoing::Goal { slot: _slot, change, reply, stopped } => {
                    let _ = reply.send(session.change_goal(change, stopped).await);
                }
                Outgoing::Reload { slot: _slot, server, reply } => {
                    drop(reply.send(session.reload_tool_server(&server).await));
                }
                Outgoing::Wake(Wake::Agent) => session.handle_wake_agent().await,
                Outgoing::StartAgain(_slot, started) => drop(started.send(session.start_again().await)),
                Outgoing::Wake(Wake::TellTheMode) => session.tell_the_mode().await,
                Outgoing::Wake(Wake::ReconnectToolServers) => session.reconnect_tool_servers().await,
                Outgoing::Wake(Wake::AfterTheTurn) => {
                    session.reconnect_tool_servers().await;
                    session.after_the_turn().await;
                }
                Outgoing::Answer { slot: _slot, approval, decision, run } => {
                    session.deliver_answer(approval, decision, run).await;
                }
                Outgoing::Wake(Wake::Allowed { agent, first, through }) => {
                    session.give_allowed(agent, first, through).await;
                }
                Outgoing::Wake(Wake::PendingStop) => {
                    session.wait_for_the_worker().await;
                    session.carry_out_pending_stop().await;
                }
                Outgoing::CarryOutClose { slot: _slot, through, stopped } => {
                    session.carry_out_close(through, stopped).await;
                }
                #[cfg(test)]
                Outgoing::Flush(done) => drop(done.send(())),
            }
        }
    };
    tokio::select! {
        biased;
        () = session.until_ended() => {}
        () = deliver => {}
    }
}

impl LiveState {
    fn waiting_to_deliver(&self) -> impl Iterator<Item = Seq> + '_ {
        self.progress.queue.untaken().iter().copied().filter(|seq| self.handed_through.is_none_or(|h| *seq > h))
    }
}

impl LiveSession {
    pub(crate) fn has_prompt_to_deliver(&self) -> bool {
        self.state.lock().waiting_to_deliver().next().is_some()
    }

    /// Hands the prompts through `seq` over to the agent, unless the worker can't be reached and is one that doesn't
    /// say what it holds of its agents' lines: a hub that restarted before it was back couldn't tell what it was
    /// handed, so the prompt is recorded as dropped. A worker the hub hasn't heard from is waited for.
    pub(in super::super) async fn hand_over_line(&self, seq: Seq, slot: Option<OwnedSemaphorePermit>) {
        let unsayable =
            self.hub().is_ok_and(|hub| hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(false));
        if !unsayable {
            return self.outgoing.push(Outgoing::Deliver { seq, slots: slot });
        }
        self.drop_if_untaken(seq).await;
        let message = "The agent's machine can't be reached, and its worker can't be sent a prompt to keep for when it can, so the prompt wasn't sent.";
        self.record_or_log(
            Origin::Hub,
            EventBody::Notice { level: protocol::event::NoticeLevel::Error, message: message.into(), subagent: None },
        )
        .await;
    }

    pub(in super::super) fn worker_cant_keep_an_answer(&self) -> bool {
        self.hub().is_ok_and(|hub| hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(false))
    }

    pub(crate) async fn goal(&self, change: protocol::client::agent::GoalChange) -> Result<(), ApiError> {
        let slot = self.reserve()?;
        let stopped = self.stops.subscribe();
        let (reply, answer) = oneshot::channel();
        {
            let _order = self.submitting.lock().await;
            self.outgoing.push(Outgoing::Goal { change, stopped, reply, slot });
        }
        answer.await.map_err(|_| crate::error::internal("the session has stopped"))?
    }

    pub(crate) async fn reload(&self, server: protocol::capability::setup::ServerName) -> Result<(), ApiError> {
        let slot = self.reserve()?;
        let (reply, answer) = oneshot::channel();
        {
            let _order = self.submitting.lock().await;
            self.outgoing.push(Outgoing::Reload { server, reply, slot });
        }
        answer.await.map_err(|_| crate::error::internal("the session has stopped"))?
    }

    #[cfg(test)]
    pub(crate) async fn delivered(&self) {
        self.queue_read().await;
        let (done, delivered) = oneshot::channel();
        self.outgoing.push(Outgoing::Flush(done));
        let _ = delivered.await;
    }

    /// Hands the recorded prompts through `through` over to the agent once setup has ended and the worker is connected,
    /// so a prompt a restart left in the line goes before one recorded since. What never reaches an agent goes in the
    /// log, since no agent will say so.
    async fn deliver_recorded(&self, through: Seq) {
        let Ok(hub) = self.hub() else { return };
        let mut stopped = self.stops.subscribe();
        if self.next_to_hand_over(through).is_none() || self.cancelling.try_lock().is_err() {
            return;
        }
        tokio::select! {
            () = async {
                hub.wait_for_setup(&self.workspace_id).await;
                hub.wait_until_connected(&self.workspace_id).await;
            } => {}
            _ = stopped.changed() => return,
        }
        let Ok(_prompt) = hub.prompt_guard().await else { return };
        // A stop asked meanwhile comes first, so what it stops isn't what's handed over now.
        self.carry_out_pending_stop().await;
        // Before it, as a tool server the person has signed in to may not have reached the run, which then has it. It
        // isn't handed over yet, so it starts no turn that would put that off.
        while self.next_to_hand_over(through).is_some() {
            self.reconnect_tool_servers().await;
            let _handing = self.handing.lock().await;
            // Stop can still be recording the queue hold when the previous handoff finishes.
            if stopped.has_changed().unwrap_or(true) || self.cancelling.try_lock().is_err() {
                return;
            }
            let Some(seq) = self.next_to_hand_over(through) else { return };
            self.state.lock().handed_through = Some(seq);
            if self.deliver(&hub, seq).await == Handed::LeftForItsWorker {
                // The rest follow it, in order, once the worker is back and the line is taken up.
                return;
            }
        }
    }

    /// When the worker's connection has ended and the worker says what it holds of its agents' lines. One that doesn't
    /// can't be asked, so what was on its way is recorded as dropped.
    pub(super) fn left_for_its_worker(&self, hub: &Hub) -> bool {
        hub.is_disconnected(&self.workspace_id) && hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(true)
    }

    fn next_to_hand_over(&self, through: Seq) -> Option<Seq> {
        self.state.lock().waiting_to_deliver().next().filter(|seq| *seq <= through)
    }

    pub(in super::super) async fn wait_for_the_worker(&self) {
        if let Ok(hub) = self.hub() {
            hub.wait_until_connected(&self.workspace_id).await;
        }
    }

    /// Records each prompt not yet handed over as dropped, as a stop does, so it's never sent. One being handed over
    /// now is waited for, and is the agent's to drop.
    pub(in super::super) async fn take_back_what_wasnt_handed_over(&self) {
        let _handing = self.handing.lock().await;
        self.take_back(None).await;
    }

    /// Those recorded through `through`, or all of them. The caller holds `handing`.
    pub(super) async fn take_back(&self, through: Option<Seq>) {
        let asked_before = |seq: &Seq| through.is_none_or(|through| *seq <= through);
        let waiting: Vec<Seq> = self.state.lock().waiting_to_deliver().filter(asked_before).collect();
        for prompt in waiting {
            self.drop_if_untaken(prompt).await;
        }
    }

    /// Withdraws what was asked of the agent before the chat closed and hasn't been handed over, and stops the agent,
    /// as [`LiveSession::stop_the_agent_it_had`] says. Everything this task carried out before was asked before the
    /// close, what it keeps for the turn's end among it, and it started no agent since the chat closed, so the agent
    /// stopped here is the one the chat had then. What was asked since the chat was opened again comes after.
    async fn carry_out_close(&self, through: Seq, stopped: oneshot::Sender<Result<(), ApiError>>) {
        {
            let _handing = self.handing.lock().await;
            self.take_back(Some(through)).await;
        }
        self.take_back_what_waited_for_the_turns_end().await;
        {
            let mut state = self.state.lock();
            if state.closing == Some(through) {
                state.closing = None;
            }
        }
        self.stop_the_agent_it_had(stopped).await;
    }

    pub(super) fn stop_when_reached(&self, stopping: Stopping) {
        {
            let mut state = self.state.lock();
            state.pending_stop = Some(match (state.pending_stop, stopping) {
                (Some(Stopping::Stop), _) | (_, Stopping::Stop) => Stopping::Stop,
                _ => Stopping::Cancel,
            });
        }
        self.outgoing.wake(Wake::PendingStop);
    }

    /// Hold it before interrupting. Even a turn which finishes normally while a stop is on the way must leave it held.
    pub(in super::super) async fn hold_the_queue(&self) {
        let Ok(hub) = self.hub() else { return };
        let _in_order = self.recording.lock().await;
        let id = self.id.clone();
        match hub.blocking(move |store| store.hold_queue(&id)).await {
            Ok(true) => {
                self.state.lock().progress.queue.hold(true);
                if let Err(e) = self.announce(&hub).await {
                    warn!(name: "queue.hold_untold", session_id = %self.id, error = %e, "Couldn't tell of a held queue");
                }
            }
            Ok(false) => {}
            Err(e) => {
                error!(name: "queue.hold_unrecorded", session_id = %self.id, error = %e, "Couldn't hold the queue");
            }
        }
    }

    /// If there's still an agent to stop: one found gone with its worker leaves nothing to.
    pub(in super::super) async fn carry_out_pending_stop(&self) {
        let Some(stopping) = self.state.lock().pending_stop.take() else { return };
        if !self.agent_running() {
            return;
        }
        let stopped = match stopping {
            Stopping::Stop => self.handle_stop_now().await,
            Stopping::Cancel => self.handle_cancel_now().await,
        };
        if let Err(e) = stopped {
            warn!(name: "session.stop_unsent", session_id = %self.id, error = %e, "Couldn't stop the agent as asked");
        }
    }

    /// Gives the agent an answer kept while its worker couldn't be reached, unless the agent has gone.
    async fn deliver_answer(&self, approval: ApprovalId, decision: Decision, run: RunId) {
        self.wait_for_the_worker().await;
        self.carry_out_pending_stop().await;
        self.state.lock().kept_answers.remove(&approval);
        if self.state.lock().agent.map(|agent| agent.run) != Some(run) {
            return;
        }
        if let Err(e) = self.pass_on(approval, decision).await {
            warn!(name: "session.answer_unsent", session_id = %self.id, error = %e, "Couldn't give the agent an answer");
        }
    }
}
