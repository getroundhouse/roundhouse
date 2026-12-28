use std::future::{Future, ready};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::SetupAttempt;
use protocol::worker::setup::{SetupOutcome, SetupRefused, SetupState, SetupWorkspace, WorkspaceSetup};
use rrpc::{Context, Feed, HandlerResult};
use tokio::sync::watch;

use super::super::super::State;
use super::super::service::Service;
use super::script::{STOP_GRACE, set_up};
use crate::setup;

const LOG_TAIL_BYTES: u64 = 256 * 1024;
/// Longer than any process that can be killed takes to go.
const SEEN_TO_EXIT_WITHIN: Duration = Duration::from_secs(5);

impl WorkspaceSetup for Service {
    fn status(&self, _: Context) -> impl Future<Output = rrpc::Result<Feed<SetupState, SetupState>>> {
        ready(Ok(super::super::progress::follow(self.state.setup.status.subscribe())))
    }

    fn start(
        &self,
        cx: Context,
        attempt: SetupAttempt,
        request: SetupWorkspace,
    ) -> impl Future<Output = HandlerResult<Result<(), SetupRefused>>> {
        ready(cx.reply(SetupRuns::start(&self.state, attempt, request)))
    }

    fn cancel(&self, cx: Context, attempt: SetupAttempt) -> impl Future<Output = HandlerResult<()>> {
        self.state.setup.cancel(attempt);
        ready(cx.reply(()))
    }

    fn log(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        let log = setup::setup_log_path(&self.state.config.state_dir);
        ready(cx.reply(setup::read_log_tail(&log, LOG_TAIL_BYTES)))
    }
}

/// The one setup script that can run at a time, and how the last one ended.
pub(in crate::serve) struct SetupRuns {
    status: watch::Sender<(u64, SetupState)>,
    asked: Mutex<Asked>,
}

struct Asked {
    closed: bool,
    /// Tells the current run to stop.
    stop: watch::Sender<bool>,
}

impl Default for SetupRuns {
    fn default() -> Self {
        let asked = Asked { closed: false, stop: watch::Sender::new(false) };
        Self { status: watch::Sender::new((0, SetupState::Idle)), asked: Mutex::new(asked) }
    }
}

impl SetupRuns {
    pub(super) fn start(
        state: &Arc<State>,
        attempt: SetupAttempt,
        request: SetupWorkspace,
    ) -> Result<(), SetupRefused> {
        let runs = &state.setup;
        // Held while deciding, so of two asked for at once only one runs, and none starts once closed.
        let mut asked = runs.asked.lock();
        match runs.status.borrow().1 {
            SetupState::Running(current) | SetupState::Ended { attempt: current, .. } if current == attempt => {
                return Ok(());
            }
            SetupState::Running(_) => return Err(SetupRefused::Busy),
            SetupState::Idle | SetupState::Ended { .. } => {}
        }
        if asked.closed {
            return Err(SetupRefused::Closed);
        }
        let (stop, stopping) = watch::channel(false);
        asked.stop = stop;
        runs.tell(SetupState::Running(attempt));
        let running = Running { state: state.clone(), attempt, outcome: None };
        tokio::spawn(running.run(request, stopping));
        Ok(())
    }

    pub(super) fn cancel(&self, attempt: SetupAttempt) {
        let asked = self.asked.lock();
        if self.status.borrow().1 == SetupState::Running(attempt) {
            asked.stop.send_replace(true);
        }
    }

    /// Lets no more start, for good. One that's running goes on.
    pub(in crate::serve) fn close(&self) {
        self.asked.lock().closed = true;
    }

    /// Lets no more start, stops the script that's running and waits for it and what it started to go. An error says
    /// they weren't seen to, and asking again waits again.
    pub(in crate::serve) async fn end(&self) -> Result<(), String> {
        {
            let mut asked = self.asked.lock();
            asked.closed = true;
            asked.stop.send_replace(true);
        }
        let mut status = self.status.subscribe();
        let ended = status.wait_for(|(_, state)| !matches!(state, SetupState::Running(_)));
        match tokio::time::timeout(STOP_GRACE + SEEN_TO_EXIT_WITHIN, ended).await {
            // `self` has the sender, so it's never closed.
            Ok(_) => Ok(()),
            Err(_) => Err("the setup script is still running".into()),
        }
    }

    #[cfg(test)]
    pub(in crate::serve) async fn run_to_end(state: &Arc<State>, request: SetupWorkspace) -> SetupOutcome {
        let attempt = SetupAttempt(state.setup.status.borrow().0 + 1);
        Self::start(state, attempt, request).unwrap();
        state.setup.ended(attempt).await
    }

    #[cfg(test)]
    pub(super) async fn ended(&self, attempt: SetupAttempt) -> SetupOutcome {
        let mut status = self.status.subscribe();
        let ended =
            status.wait_for(|(_, state)| matches!(state, SetupState::Ended { attempt: a, .. } if *a == attempt));
        let (_, state) = waiting::task::for_signal("setup to end", ended).await.unwrap().clone();
        let SetupState::Ended { outcome, .. } = state else { unreachable!("waited for it to end") };
        outcome
    }

    fn tell(&self, state: SetupState) {
        self.status.send_modify(|current| *current = (current.0 + 1, state));
    }
}

/// Says how the attempt ended however its task does, so nothing waits on one that has gone.
struct Running {
    state: Arc<State>,
    attempt: SetupAttempt,
    outcome: Option<SetupOutcome>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let outcome = self.outcome.take().unwrap_or_else(|| SetupOutcome::Failed("setup stopped unexpectedly".into()));
        self.state.setup.tell(SetupState::Ended { attempt: self.attempt, outcome });
    }
}

impl Running {
    async fn run(mut self, request: SetupWorkspace, stopping: watch::Receiver<bool>) {
        let ran = set_up(&self.state, request, stopping).await;
        self.outcome = Some(ran.unwrap_or_else(|e| SetupOutcome::Failed(e.message)));
    }
}
