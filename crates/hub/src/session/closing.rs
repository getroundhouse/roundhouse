use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::event::ExitReason;
use protocol::model::{RunId, Session};
use protocol::worker::{AgentStop, Delivery};
use tokio::sync::{broadcast, oneshot};
use tracing::warn;

use super::commands::Outgoing;
use super::{Live, LiveSession};
use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::store::operations::{Operation, Pending, Saved};
use crate::worker_link::WorkerLink;

/// How long a worker has to answer a stop, from when it's sent. It answers once the agent has exited and what it said
/// last is read: three seconds before the agent is killed, and up to five each for the three streams an adapter reads
/// to their ends, which a process the agent left behind can hold open. That's eighteen, so a worker that takes this
/// long is stuck.
pub(crate) const STOPPED_WITHIN: Duration = Duration::from_secs(30);

/// How long closing a chat waits to hear its agent stopped, from when the chat is closed. Longer than
/// [`STOPPED_WITHIN`], so with nothing ahead of the stop whoever closed the chat hears what came of the worker. The
/// stop may not have been sent by then, with a file or an earlier prompt still on its way to the agent, and that's
/// nothing of the worker's doing.
pub(crate) const STOP_ANSWERED_WITHIN: Duration = Duration::from_secs(35);

/// What the delivery task tells of the stop, for a chat that had an agent as it closed.
type StopAnswer = oneshot::Receiver<Result<(), ApiError>>;

impl LiveSession {
    /// Closes the chat, and then stops the agent it had. The stop is the delivery task's, so opening the chat again,
    /// reading it and sending in it wait for no worker.
    pub(crate) async fn close(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let slot = self.reserve()?;
        let closed_at = hub.now_ms();
        let id = self.id.clone();
        let (told, stopping) = {
            // An agent being started right now finishes first, and is the one this stops.
            let starts = self.configuring.lock().await;
            let (let_go_of, told) = hub.committing(move |store| store.set_session_closed(&id, Some(closed_at))).await?;
            self.announce_questions(&hub).await;
            let stopping = self.close_live(closed_at, slot);
            // Closing it ended its waits, whose records keep what they last read from now, and which may have been
            // keeping the machine awake.
            hub.wait_reads_settled().await;
            hub.work_changed();
            hub.let_go_of_bytes(&FileFor::Session(self.id.clone()), &let_go_of).await;
            // Closing it ended its waits. It's closed whether or not they come off its list.
            if let Err(e) = self.unlist_waits_holding(&starts).await {
                warn!(
                    name: "session.waits_not_cleared",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't take a closed chat's waits off its list"
                );
            }
            (told, stopping)
        };
        // It's closed whether or not the agent stops cleanly, so everyone hears that first.
        let announced = self.announce(&hub).await;
        let stopped = self.stop_after_close(&hub, stopping).await;
        hub.after_judging(told).await;
        stopped?;
        announced
    }

    /// Closes the live copy and has the delivery task carry the close out, in one step, so each prompt is either
    /// recorded before it, and withdrawn, or handed on after it, for the chat as it is by then. Returns what will
    /// tell of the stop, if there's an agent to stop.
    fn close_live(&self, closed_at: i64, slot: tokio::sync::OwnedSemaphorePermit) -> Option<StopAnswer> {
        let (stopped, stopping) = oneshot::channel();
        let running = {
            let mut state = self.state.lock();
            state.closed_at_ms = Some(closed_at);
            let through = state.last_seq;
            state.closing = Some(through);
            self.outgoing.push(Outgoing::CarryOutClose { through, stopped, slot });
            state.agent.is_some()
        };
        self.stops.send_replace(());
        running.then_some(stopping)
    }

    /// Closing the chat already claimed the key. Only confirm once the worker has answered or there's no agent. A
    /// worker that can't be reached, or doesn't answer in time, has said nothing of the agent, which may be running
    /// yet.
    async fn stop_after_close(&self, hub: &Hub, stopping: Option<StopAnswer>) -> Result<(), ApiError> {
        let unconfirmed = || ApiError::new(ErrorCode::Worker, Pending::StopAfterClose.message());
        let operation = Operation::current();
        let kept = self.worker_unreachable();
        if kept {
            self.hold_the_queue().await;
        }
        match stopping {
            // Kept for when the worker is back, which only a caller that can ask again is told.
            Some(_) if kept && operation.is_none() => return Ok(()),
            Some(_) if kept => return Err(unconfirmed()),
            Some(stopping) => match tokio::time::timeout(STOP_ANSWERED_WITHIN, stopping).await {
                Ok(Ok(stopped)) => stopped?,
                // The time ran out, or the chat was deleted with the stop on its way.
                Err(_) | Ok(Err(_)) => return Err(unconfirmed()),
            },
            None => {}
        }
        let Some(op) = operation else { return Ok(()) };
        op.confirming(Pending::StopAfterClose).save_control(hub, Saved::Session(self.id.clone())).await?;
        Ok(())
    }

    /// Stops the agent the chat had as it closed, once its worker can be reached, and tells `stopped` what the worker
    /// made of that. What's asked of the chat's agent next waits for the agent's exit to be recorded, as a restart
    /// that cuts it short does, since only what the agent says last settles what it was handed and hadn't taken. It
    /// waits no longer than [`LiveSession::until_its_exit_is_recorded`] does. Only the delivery task does this.
    pub(super) async fn stop_the_agent_it_had(&self, stopped: oneshot::Sender<Result<(), ApiError>>) {
        self.wait_for_the_worker().await;
        // Whoever closed the chat may have stopped waiting.
        let tell = |answer| drop(stopped.send(answer));
        let Some(link) = self.hub().ok().and_then(|hub| hub.existing_worker(&self.workspace_id)) else {
            // Its worker has gone, and its agents with it.
            return tell(Ok(()));
        };
        // Before the stop, so the agent's exit, however soon it's recorded, is heard.
        let live = self.subscribe();
        let had = self.state.lock().agent.filter(|agent| agent.link == link.id).map(|agent| agent.run);
        match link.call_within(STOPPED_WITHIN, self.stop()).await {
            // Either way the worker runs no agent for the chat now. Neither says the exit was sent first.
            Ok(Ok(Delivery::Delivered | Delivery::AgentNotRunning | Delivery::AfterTheTurn)) => {
                tell(Ok(()));
                if let Some(run) = had {
                    self.until_its_exit_is_recorded(run, live).await;
                }
            }
            // The worker refused, so the chat has its agent yet, and what's asked next is that agent's. Or the link
            // ended with the stop on its way, and nothing says whether the worker has it. It isn't sent again, as
            // nothing sent a worker is.
            Ok(Err(unstopped)) => {
                tell(Err(unstopped));
                self.its_agent_went_with(&link).await;
            }
            Err(late) => {
                // A connected worker that misses a deadline is ended, as one that fails what the hub sets on it is.
                // Ending this link ends no worker that has replaced it.
                if link.is_open() {
                    warn!(
                        name: "worker.stop_unanswered",
                        link = %link,
                        session_id = %self.id,
                        within = ?STOPPED_WITHIN,
                        "Ending a worker's link, which didn't answer a stop of a chat's agent in time"
                    );
                    link.kill();
                }
                tell(Err(late.into()));
                self.its_agent_went_with(&link).await;
            }
        }
    }

    /// Records that the chat's agent went with `link`, if the link has ended for good, as its reader tells every chat
    /// of its workspace in time. That can come after this task has gone on to what's asked next, which would then be
    /// taken for something the agent that went was handed. It's the worker that's known to be lost, not the agent to
    /// have exited: the worker's provider clears the instance before another worker starts there.
    async fn its_agent_went_with(&self, link: &WorkerLink) {
        if !link.is_open() && !link.connection_dropped() {
            self.agent_lost(link.id, ExitReason::WorkerLost).await;
        }
    }

    fn stop(&self) -> AgentStop {
        AgentStop { session_id: self.id.clone() }
    }

    /// A worker answers a stop once the agent has exited, and sends what the agent said last and its exit after, so
    /// this ends soon after the answer, or as the worker's link does. The worker answered, so it isn't ended for an
    /// exit that takes longer than [`STOPPED_WITHIN`]: the delivery task goes on, and the chat's agent can't be asked
    /// until the exit is recorded, as [`LiveSession::stopped_agent_has_gone`] says.
    async fn until_its_exit_is_recorded(&self, run: RunId, live: broadcast::Receiver<Live>) {
        if tokio::time::timeout(STOPPED_WITHIN, self.until_gone(run, live)).await.is_ok() {
            return;
        }
        warn!(
            name: "session.exit_unheard",
            session_id = %self.id,
            %run,
            within = ?STOPPED_WITHIN,
            "A worker said it stopped an agent whose exit hasn't been recorded, so the chat's agent can't be asked"
        );
        self.state.lock().exit_unheard = Some(run);
    }

    /// Refuses what's asked of the chat's agent while that's a run its worker said it stopped, whose exit wasn't
    /// recorded in time. Only what that run says last settles what it was handed and hadn't taken, so it's sent
    /// nothing, and no agent takes its place to be handed that again. A prompt sent meanwhile is refused, and one
    /// that was waiting for the exit is recorded as dropped, saying why. The run's exit, or the loss of its worker,
    /// leaves the chat no agent, which ends this.
    pub(super) fn stopped_agent_has_gone(&self) -> Result<(), ApiError> {
        let state = self.state.lock();
        if state.agent.is_some_and(|agent| state.exit_unheard == Some(agent.run)) {
            let why = "This chat couldn't finish stopping. Try again later, or start a new chat in this workspace.";
            return Err(ApiError::new(ErrorCode::Conflict, why));
        }
        Ok(())
    }

    pub(super) async fn can_be_asked(&self, hub: &Hub) -> Result<(), ApiError> {
        if self.is_closed() {
            return Err(ApiError::new(ErrorCode::Conflict, "this chat is closed"));
        }
        self.stopped_agent_has_gone()?;
        hub.ready_workspace(&self.workspace_id).await.map(drop)
    }

    pub(crate) async fn reopen(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let id = self.id.clone();
        {
            // As closing it does, so the record and the live copy agree on which of the two came last. Without it a
            // chat opened again between closing's record and its live copy is open on record and takes no prompt.
            let _closes = self.configuring.lock().await;
            hub.committing(move |store| store.set_session_closed(&id, None)).await?;
            self.state.lock().closed_at_ms = None;
        }
        self.announce(&hub).await
    }
}
