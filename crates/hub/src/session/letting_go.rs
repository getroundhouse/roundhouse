//! Stopping a chat's run so that another can start in its place, as moving the chat to another account and restarting
//! its agent do.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::RunId;
use tokio::sync::broadcast;

use super::{Live, LiveSession};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LettingGo {
    /// The run is left alone, or there's none.
    Nothing,
    /// One with nothing to cut short. The session lets go of it before it's stopped, so no prompt reaches it and its
    /// exit changes nothing.
    LetGo,
    /// One that counts as running, as the run `run`, which the person said to stop anyway. Its exit cuts short what it
    /// was doing, as a stop does.
    CutShort { run: RunId },
}

impl LiveSession {
    /// Decides how the session's agent, the run `run`, is stopped. The caller holds the lock events are recorded under,
    /// so a prompt is either recorded first, and finds the agent at work, or after, and finds it gone. Refused with
    /// `NeedsForce`, saying `why`, changing nothing, when the agent counts as running and `force` doesn't say to stop
    /// it anyway.
    pub(super) fn letting_go(&self, run: RunId, force: bool, why: &str) -> Result<LettingGo, ApiError> {
        // Not one its worker said it stopped and whose exit hasn't come, which cutting it short would wait for, and
        // which alone settles what the run was handed.
        self.stopped_agent_has_gone()?;
        if self.counts_as_running() {
            if !force {
                return Err(ApiError::new(ErrorCode::NeedsForce, why));
            }
            return Ok(LettingGo::CutShort { run });
        }
        self.state.lock().agent = None;
        Ok(LettingGo::LetGo)
    }

    /// Stops the run, and waits for a run that's cut short until its exit is recorded, so everything it said before is
    /// recorded too. The caller holds the lock a launch holds while it starts the agent, so none starts meanwhile.
    pub(super) async fn let_go(&self, letting_go: LettingGo) -> Result<(), ApiError> {
        // Before the stop, so the agent's exit, however soon it's recorded, is heard.
        let live = matches!(letting_go, LettingGo::CutShort { .. }).then(|| self.subscribe());
        // Not under the lock events are recorded under, since the stop's reply comes on the stream that also brings the
        // agent's exit to be recorded.
        let stopped = if letting_go == LettingGo::Nothing { Ok(()) } else { self.handle_stop().await };
        if let (LettingGo::CutShort { run }, Some(live), Ok(())) = (letting_go, live, &stopped) {
            self.until_gone(run, live).await;
        }
        stopped
    }

    /// Waits until the run's exit is recorded, or its worker has gone.
    pub(super) async fn until_gone(&self, run: RunId, mut live: broadcast::Receiver<Live>) {
        let waiting = Self::note_waiting_for_exit(self);
        while self.state.lock().agent.is_some_and(|agent| agent.run == run) {
            if let Err(broadcast::error::RecvError::Closed) = live.recv().await {
                break;
            }
        }
        ExitWaitGuard::finish(waiting);
    }

    #[cfg(test)]
    pub(crate) fn waiting_for_exit(&self) -> bool {
        self.state.lock().waiting_for_exit
    }

    #[cfg(test)]
    fn note_waiting_for_exit(session: &Self) -> ExitWaitGuard<'_> {
        session.state.lock().waiting_for_exit = true;
        ExitWaitGuard(session)
    }

    #[cfg(not(test))]
    fn note_waiting_for_exit(_session: &Self) -> ExitWaitGuard {
        ExitWaitGuard
    }
}

#[cfg(test)]
struct ExitWaitGuard<'a>(&'a LiveSession);

#[cfg(test)]
impl ExitWaitGuard<'_> {
    fn finish(_guard: Self) {}
}

#[cfg(test)]
impl Drop for ExitWaitGuard<'_> {
    fn drop(&mut self) {
        self.0.state.lock().waiting_for_exit = false;
    }
}

#[cfg(not(test))]
struct ExitWaitGuard;

#[cfg(not(test))]
impl ExitWaitGuard {
    fn finish(_guard: Self) {}
}
