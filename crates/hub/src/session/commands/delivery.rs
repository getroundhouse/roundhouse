//! Getting what was recorded to the agent, in the order it was recorded, on a task of the chat's own, so waiting for the
//! agent to be reachable holds up nothing else the chat is asked.
//!
//! A chat's commands each have the chat's one command task record what they ask, answer the client, and hand what
//! has to reach the agent on to this task, which carries it out one at a time, in the order it was handed on. It waits
//! for setup to end and for the workspace's worker to be connected before it hands a prompt over, starts the agent if
//! it has to, as [`LiveSession::ensure_agent`] does, and goes on to the next once that one's been handed over.
//!
//! The line of what's to reach the agent is the log, with the store's queue for what's queued, not this task's: a
//! prompt is recorded the moment it's sent, and stays among the session's untaken ones, oldest first, until the agent
//! takes or drops it. What's handed on here is only each one's place in the log, its `seq`, which the task reads the
//! prompt back by when it's its turn, so nothing but what it's handing over now is its own. A prompt dropped meanwhile,
//! as one is when the agent is lost, is no longer untaken, so it's skipped.

use std::sync::Arc;

use protocol::capability::approvals::Decision;
use protocol::event::EventBody;
use protocol::model::{ApprovalId, RunId, Seq};
use tokio::sync::mpsc;
use tracing::{error, warn};

use super::super::{LiveSession, Origin, Stopping};
use super::requests::Asking;
use crate::hub::Hub;
use crate::store::Store;

/// What the command task hands the delivery task, each after what was handed on before it.
pub(in super::super) enum Outgoing {
    /// The prompt, or the request to compact, recorded at `seq`.
    Deliver { seq: Seq },
    /// Starts the agent, if it's waiting on nothing but a wait, as [`LiveSession::handle_wake_agent`] says.
    WakeAgent,
    /// Tells the run how the person talks with the agent, if that changed.
    TellTheMode,
    /// Asks the run to connect again to each tool server that's due.
    ReconnectToolServers,
    /// Sends what was kept for the turn's end, which has come.
    AfterTheTurn,
    /// The answer to an approval the run `run` asked, which was recorded while its worker couldn't be reached.
    Answer { approval: ApprovalId, decision: Decision, run: RunId },
    /// Carries out the stop or cancel kept for when the worker can be reached.
    PendingStop,
    /// Resolves once everything handed on before it has been carried out, for a test to look at what that did.
    #[cfg(test)]
    Flush(tokio::sync::oneshot::Sender<()>),
}

/// What became of something the agent was to be handed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Handed {
    /// The agent's run was given it, or the log says why it never will be.
    Settled,
    /// The worker's connection ended with it on its way, so only the worker can say whether its agent has it. It stays
    /// in the line, as handed over, and nothing says it was dropped: once the worker dials back, taking up the line
    /// hands it over again unless the worker says the agent holds it, as [`LiveSession::take_up_line`] says. One
    /// whose worker comes back without the agent, or never does, is dropped then, as whatever the agent was handed is.
    LeftForItsWorker,
}

pub(crate) async fn run_delivery(session: Arc<LiveSession>, mut outgoing: mpsc::UnboundedReceiver<Outgoing>) {
    loop {
        let next = tokio::select! {
            next = outgoing.recv() => next,
            () = session.until_ended() => None,
        };
        let Some(next) = next else { return };
        let carrying_out = async {
            match next {
                Outgoing::Deliver { seq } => session.deliver_recorded(seq).await,
                Outgoing::WakeAgent => session.handle_wake_agent().await,
                Outgoing::TellTheMode => session.tell_the_mode().await,
                Outgoing::ReconnectToolServers => session.reconnect_tool_servers().await,
                Outgoing::AfterTheTurn => {
                    session.reconnect_tool_servers().await;
                    session.after_the_turn().await;
                }
                Outgoing::Answer { approval, decision, run } => session.deliver_answer(approval, decision, run).await,
                Outgoing::PendingStop => {
                    session.wait_for_the_worker().await;
                    session.carry_out_pending_stop().await;
                }
                #[cfg(test)]
                Outgoing::Flush(done) => drop(done.send(())),
            }
        };
        tokio::select! {
            () = carrying_out => {}
            () = session.until_ended() => return,
        }
    }
}

impl LiveSession {
    /// Hands the prompt, or request to compact, recorded at `seq` to the delivery task, unless the worker it's for can't be
    /// reached and is one that doesn't say what it holds of its agents' lines. Such a worker can't be kept a prompt for:
    /// a hub that restarted before it was back couldn't tell what it was handed, so the prompt is recorded as dropped,
    /// as `main` does. A worker the hub hasn't heard from, as one an earlier hub left that hasn't dialed, is waited for,
    /// and what it turns out not to say is dropped when it's taken up, as [`LiveSession::take_up_line`] says.
    pub(in super::super) async fn hand_over_line(&self, seq: Seq) {
        let unsayable =
            self.hub().is_ok_and(|hub| hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(false));
        if !unsayable {
            return self.hand_over(Outgoing::Deliver { seq });
        }
        self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: seq }).await;
        let message = "The agent's machine can't be reached, and its worker can't be sent a prompt to keep for when it can, so the prompt wasn't sent.";
        self.record_or_log(
            Origin::Hub,
            EventBody::Notice { level: protocol::event::NoticeLevel::Error, message: message.into(), subagent: None },
        )
        .await;
    }

    /// Whether the worker the hub can't reach is one that can't be sent an answer to keep, as a prompt can't.
    pub(in super::super) fn worker_cant_keep_an_answer(&self) -> bool {
        self.hub().is_ok_and(|hub| hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(false))
    }

    /// Hands `next` to the delivery task, after what was handed to it before.
    pub(in super::super) fn hand_over(&self, next: Outgoing) {
        if self.outgoing.send(next).is_err() {
            warn!(name: "session.delivery_stopped", session_id = %self.id, "Handed on to a chat that's stopped");
        }
    }

    /// Returns once everything handed to the delivery task so far has been carried out.
    #[cfg(test)]
    pub(crate) async fn delivered(&self) {
        let (done, delivered) = tokio::sync::oneshot::channel();
        self.hand_over(Outgoing::Flush(done));
        let _ = delivered.await;
    }

    /// Gets what the agent hasn't been handed of the line, up to what's recorded at `through`, to it, in the order it was
    /// recorded, once setup has ended and the worker is connected, leaving what the agent has taken or dropped since.
    /// So a prompt a restart left in the line, which the worker doesn't hold, goes before one recorded since. Failures
    /// go in the log, and so does what never reaches an agent, since no agent will say so.
    async fn deliver_recorded(&self, through: Seq) {
        let Ok(hub) = self.hub() else { return };
        hub.wait_for_setup(&self.workspace_id).await;
        // A worker whose connection dropped is waited for, and the prompt, recorded, reaches its agent once it's back.
        hub.wait_until_connected(&self.workspace_id).await;
        // A stop asked meanwhile comes first, so what it stops isn't what's handed over now.
        self.carry_out_pending_stop().await;
        // Before it, as a tool server the person has signed in to may not have reached the run, which then has it. It
        // isn't handed over yet, so it starts no turn that would put that off.
        self.reconnect_tool_servers().await;
        loop {
            let _handing = self.handing.lock().await;
            let Some(seq) = self.next_to_hand_over(through) else { return };
            self.state.lock().handed_through = Some(seq);
            let asking = match self.read_asking(&hub, seq).await {
                Ok(asking) => asking,
                Err(e) => {
                    error!(name: "session.prompt_unread", session_id = %self.id, error = %e, "Couldn't read a prompt back");
                    self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: seq }).await;
                    continue;
                }
            };
            if self.deliver(&hub, seq, asking).await == Handed::LeftForItsWorker {
                // The rest follow it, in order, once the worker is back and the line is taken up.
                return;
            }
        }
    }

    /// Whether what failed to reach the agent is left for its worker to say, which is when the worker's connection has
    /// ended, as the hub says before the calls on it fail, and the worker is one that says what it holds of its
    /// agents' lines. One that doesn't can't be asked, so what was on its way to it is recorded as dropped, as
    /// [`LiveSession::hand_over_line`] records what's sent while it's away.
    pub(super) fn left_for_its_worker(&self, hub: &Hub) -> bool {
        hub.is_disconnected(&self.workspace_id) && hub.disconnected.says_what_it_holds(&self.workspace_id) == Some(true)
    }

    /// The oldest of the line up to `through` that the agent hasn't been handed, if any.
    fn next_to_hand_over(&self, through: Seq) -> Option<Seq> {
        let state = self.state.lock();
        let handed = state.handed_through;
        state.progress.queue.untaken().iter().copied().find(|seq| *seq <= through && handed.is_none_or(|h| *seq > h))
    }

    /// Returns once the workspace's worker can be reached, or at once if it can be.
    async fn wait_for_the_worker(&self) {
        if let Ok(hub) = self.hub() {
            hub.wait_until_connected(&self.workspace_id).await;
        }
    }

    /// Takes back the prompts, and requests to compact, that the agent hasn't been handed, as a stop does: each is
    /// recorded as dropped, as one the agent never took is, so it's never sent. One being handed over now is waited
    /// for, and is the agent's to drop.
    pub(in super::super) async fn take_back_what_wasnt_handed_over(&self) {
        let _handing = self.handing.lock().await;
        let waiting: Vec<Seq> = {
            let state = self.state.lock();
            let through = state.handed_through;
            state.progress.queue.untaken().iter().copied().filter(|seq| through.is_none_or(|t| *seq > t)).collect()
        };
        for prompt in waiting {
            self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt }).await;
        }
    }

    /// Keeps a stop or a cancel, asked while the worker can't be reached, for the first thing the agent is told once it
    /// can be. It holds the queue at once, since the turn may end by itself before the stop gets there, and nothing
    /// else would say the queue waits for the person.
    pub(in super::super) async fn stop_when_reached(&self, stopping: Stopping) {
        self.hold_the_queue().await;
        {
            let mut state = self.state.lock();
            state.pending_stop = Some(match (state.pending_stop, stopping) {
                (Some(Stopping::Stop), _) | (_, Stopping::Stop) => Stopping::Stop,
                _ => Stopping::Cancel,
            });
        }
        self.hand_over(Outgoing::PendingStop);
    }

    /// Holds the queue for the person, as a stopped turn does, and tells every client.
    async fn hold_the_queue(&self) {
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

    /// Carries out the stop or cancel kept for when the worker could be reached, if there's still an agent to stop: one
    /// found gone with its worker leaves nothing to.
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

    /// Gives the agent the answer to an approval it asked, once the worker can be reached, unless the agent has gone.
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

    /// What the log says was asked at `seq`.
    async fn read_asking(&self, hub: &Arc<Hub>, seq: Seq) -> Result<Asking, protocol::client::ApiError> {
        let id = self.id.clone();
        let read = move |store: &Store| store.read_events(&id, seq, 1, u64::MAX, false);
        let events = hub.blocking(read).await?;
        match events.into_iter().find(|event| event.seq == seq).map(|event| event.body) {
            Some(EventBody::UserPrompt { prompt, .. }) => Ok(Asking::Prompt(prompt)),
            Some(EventBody::CompactionAsked { keeping }) => Ok(Asking::Compact { keeping }),
            _ => Err(protocol::client::ApiError::new(
                protocol::client::ErrorCode::Internal,
                format!("event {seq} isn't something the agent is asked"),
            )),
        }
    }
}
