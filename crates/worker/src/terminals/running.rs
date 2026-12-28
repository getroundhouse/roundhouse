use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::paths;
use protocol::terminal::{
    MOST_KEPT_POINTS, TerminalBoundsReply, TerminalExit, TerminalFitReply, TerminalRowsReply, TerminalSize,
    TerminalTextReply, Typed,
};
use protocol::worker::terminals::{
    RunningTerminal, TerminalBounds, TerminalChange, TerminalFit, TerminalRows, TerminalStart, TerminalText,
    TerminalTyped,
};
use rrpc::{Change, Error, Feed};
use tokio::sync::{Notify, broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;

use super::shell::{self, Asked, Frame, Screen};
use crate::Timers;

/// Enough for a burst of keys, pastes and reads while the terminal takes in what its program writes.
pub(super) const QUEUED_FOR_A_SHELL: usize = 256;
/// Enough for every terminal of a workspace to start or end at once. A reader further behind reads the list again.
const QUEUED_CHANGES: usize = 256;
/// After a stop's grace, by when what's left has been killed. Longer than any process that can be killed takes to go.
const SEEN_TO_EXIT_WITHIN: Duration = Duration::from_secs(5);

/// The shells that run, which outlast a hub's connection.
pub(crate) struct Terminals {
    inner: Arc<Mutex<Inner>>,
    /// One start at a time, outside `inner`'s lock since it opens a PTY and starts a shell, and none while the worker
    /// decides what to stop.
    starting: tokio::sync::Mutex<()>,
    process_records_dir: PathBuf,
    /// What starts a shell on its PTY, as `worker::Config` says.
    pty_starter: PathBuf,
    timers: Timers,
}

struct Inner {
    running: HashMap<TerminalId, Running>,
    /// Numbers each change to `running`, so what follows a list is what came after it.
    changed: u64,
    changes: broadcast::Sender<(u64, TerminalChange)>,
    /// Numbers each start, so one that ends can't let go of another started with its ID.
    started: u64,
    /// Set once the worker is stopping, so a start can't add a terminal after it has decided what to stop.
    closed: bool,
}

impl Inner {
    fn started(&mut self, terminal: TerminalId, running: Running) {
        let started = RunningTerminal { terminal: terminal.clone(), opened_at_ms: running.opened_at_ms };
        self.running.insert(terminal, running);
        self.tell(TerminalChange::Started(started));
    }

    fn tell(&mut self, change: TerminalChange) {
        self.changed += 1;
        // An error only means no hub reads the list.
        let _ = self.changes.send((self.changed, change));
    }
}

pub(super) struct Running {
    pub(super) number: u64,
    pub(super) opened_at_ms: i64,
    pub(super) to_shell: mpsc::Sender<ToShell>,
    /// Apart from `to_shell`, so a terminal with too much still to take can be ended.
    pub(super) stop: Arc<Notify>,
    /// True once its shell and the job it ran in front were seen to have gone, and it's no longer listed.
    pub(super) ended: watch::Receiver<bool>,
}

/// Handled on the terminal's thread in order with what its program writes.
pub(super) enum ToShell {
    Fit(TerminalFit, oneshot::Sender<Result<TerminalFitReply, ApiError>>),
    Typed(Typed),
    Asked(Asked),
    /// In place of whatever read its screen before.
    Watch(mpsc::Sender<Frame>),
}

/// Lets go of a terminal however its thread ends, so nothing lists it or waits on it after.
pub(super) struct Ending {
    inner: Arc<Mutex<Inner>>,
    terminal: TerminalId,
    pub(super) number: u64,
    pub(super) ended: watch::Sender<bool>,
}

impl Ending {
    /// Takes the terminal out of what's running and tells whoever reads the list how it ended.
    pub(super) fn forget(&self, exit: TerminalExit) {
        let mut inner = self.inner.lock();
        if inner.running.get(&self.terminal).is_some_and(|running| running.number == self.number) {
            inner.running.remove(&self.terminal);
            inner.tell(TerminalChange::Ended { terminal: self.terminal.clone(), exit });
        }
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.forget(TerminalExit { code: None });
        self.ended.send_replace(true);
    }
}

impl Terminals {
    pub(crate) fn new(process_records_dir: PathBuf, pty_starter: PathBuf, timers: Timers) -> Self {
        let (changes, _) = broadcast::channel(QUEUED_CHANGES);
        let inner = Inner { running: HashMap::new(), changed: 0, changes, started: 0, closed: false };
        let inner = Arc::new(Mutex::new(inner));
        Self { inner, starting: tokio::sync::Mutex::new(()), process_records_dir, pty_starter, timers }
    }

    /// Does nothing if the terminal runs already.
    pub(crate) async fn start(&self, start: TerminalStart, given: Arc<Environment>) -> Result<(), ApiError> {
        allowed(start.size)?;
        // Its ID names its process records' files, so one that can't is refused.
        paths::file_name_id("a terminal's", start.terminal.as_str())?;
        let _starting = self.starting.lock().await;
        let number = {
            let mut inner = self.inner.lock();
            if inner.closed {
                return Err(ApiError::new(ErrorCode::Worker, "the worker is stopping"));
            }
            if inner.running.contains_key(&start.terminal) {
                return Ok(());
            }
            inner.started += 1;
            inner.started
        };
        let terminal = start.terminal.clone();
        let ended = watch::Sender::new(false);
        let ending = Ending { inner: self.inner.clone(), terminal: terminal.clone(), number, ended };
        let (inner, timers) = (self.inner.clone(), self.timers);
        let (records_dir, pty_starter) = (self.process_records_dir.clone(), self.pty_starter.clone());
        // Opening a PTY and starting a shell block, so not on one of the runtime's threads. Serving it is there too,
        // since a terminal's thread that can't start drops its runtime where it was started from, which mustn't be one
        // of them.
        let started = tokio::task::spawn_blocking(move || {
            let (running, serving) = shell::start(start, &records_dir, &pty_starter, timers, &given, ending)?;
            inner.lock().started(terminal, running);
            // Only once it's listed, so its end, however soon it comes, lets go of it.
            serving.serve()
        });
        started.await.map_err(|e| ApiError::new(ErrorCode::Internal, format!("starting a shell failed: {e}")))?
    }

    /// Sends what was typed to the terminal's shell, in order after the sizes and everything pressed before it.
    pub(crate) fn typed(&self, typed: TerminalTyped) -> Result<(), ApiError> {
        let TerminalTyped { terminal, typed } = typed;
        self.tell(&terminal, ToShell::Typed(typed))
    }

    /// Fits the terminal to `fit`'s size, in order after the sizes and everything pressed before it.
    pub(crate) fn fit(
        &self,
        fit: TerminalFit,
    ) -> Result<impl Future<Output = Result<TerminalFitReply, ApiError>> + use<>, ApiError> {
        allowed(fit.size)?;
        if fit.keep.len() > MOST_KEPT_POINTS {
            let why = format!("a fit keeps at most {MOST_KEPT_POINTS} cells, not {}", fit.keep.len());
            return Err(ApiError::new(ErrorCode::InvalidRequest, why));
        }
        let terminal = fit.terminal.clone();
        let (reply, fitted) = oneshot::channel();
        self.tell(&terminal, ToShell::Fit(fit, reply))?;
        Ok(async move { fitted.await.map_err(|_| not_running(&terminal))? })
    }

    /// What the terminal shows from now on, a whole picture first. Whatever read it before is sent no more.
    pub(crate) fn screen(&self, terminal: &TerminalId) -> Result<Screen, ApiError> {
        let (frames, screen) = Screen::new();
        self.tell(terminal, ToShell::Watch(frames))?;
        Ok(screen)
    }

    /// The terminals that run, and each that starts or ends after.
    pub(crate) fn list(&self) -> Feed<Vec<RunningTerminal>, TerminalChange> {
        let inner = self.inner.lock();
        let listed = inner.running.iter().map(|(terminal, running)| RunningTerminal {
            terminal: terminal.clone(),
            opened_at_ms: running.opened_at_ms,
        });
        Feed::new(listed.collect(), inner.changed).follow(Changes(inner.changes.subscribe()))
    }

    pub(crate) async fn rows(&self, asked: TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        let terminal = asked.terminal.clone();
        self.ask(&terminal, |reply| Asked::Rows(asked, reply)).await
    }

    pub(crate) async fn bounds(&self, asked: TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        let terminal = asked.terminal.clone();
        self.ask(&terminal, |reply| Asked::Bounds(asked, reply)).await
    }

    pub(crate) async fn text(&self, asked: TerminalText) -> Result<Option<TerminalTextReply>, ApiError> {
        let terminal = asked.terminal.clone();
        self.ask(&terminal, |reply| Asked::Text(asked, reply)).await
    }

    async fn ask<T>(
        &self,
        terminal: &TerminalId,
        asked: impl FnOnce(oneshot::Sender<Result<T, ApiError>>) -> Asked,
    ) -> Result<T, ApiError> {
        let (reply, answer) = oneshot::channel();
        self.tell(terminal, ToShell::Asked(asked(reply)))?;
        answer.await.map_err(|_| not_running(terminal))?
    }

    /// Has the shell and the job it runs in front end, after what was typed before. [`Terminals::list`] says once it
    /// has.
    pub(crate) fn stop(&self, terminal: &TerminalId) {
        if let Some(running) = self.inner.lock().running.get(terminal) {
            running.stop.notify_one();
        }
    }

    /// Lets no more start, for good. One already starting goes on.
    pub(crate) fn close(&self) {
        self.inner.lock().closed = true;
    }

    /// Lets no more start and ends every shell with the job it runs in front. An error names those not seen to exit in
    /// time, which asking again tries to end again.
    pub(crate) async fn stop_all(&self) -> Result<(), String> {
        self.close();
        let _starting = self.starting.lock().await;
        self.stop_running().await
    }

    /// Called with the start lock held, so a shell already starting is stopped with the rest.
    async fn stop_running(&self) -> Result<(), String> {
        let mut stopping = Vec::new();
        {
            let inner = self.inner.lock();
            for (terminal, running) in &inner.running {
                running.stop.notify_one();
                stopping.push((terminal.clone(), running.ended.clone()));
            }
        }
        // One deadline for all, since they end at once.
        let by = Instant::now() + self.timers.terminal_stop_grace + SEEN_TO_EXIT_WITHIN;
        let mut left = Vec::new();
        for (terminal, mut ended) in stopping {
            if tokio::time::timeout_at(by, ended.wait_for(|ended| *ended)).await.is_err() {
                left.push(terminal.to_string());
            }
        }
        if left.is_empty() { Ok(()) } else { Err(format!("terminals still running: {}", left.join(", "))) }
    }

    fn tell(&self, terminal: &TerminalId, told: ToShell) -> Result<(), ApiError> {
        let inner = self.inner.lock();
        let running = inner.running.get(terminal).ok_or_else(|| not_running(terminal))?;
        running.to_shell.try_send(told).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                ApiError::new(ErrorCode::Unavailable, format!("terminal {terminal} has too much still to take"))
            }
            mpsc::error::TrySendError::Closed(_) => not_running(terminal),
        })
    }
}

fn allowed(size: TerminalSize) -> Result<(), ApiError> {
    if size.is_allowed() {
        return Ok(());
    }
    let TerminalSize { cols, rows } = size;
    let TerminalSize { cols: most_cols, rows: most_rows } = TerminalSize::MOST;
    let why = format!("a terminal has from 1 to {most_cols} columns and 1 to {most_rows} rows, not {cols} by {rows}");
    Err(ApiError::new(ErrorCode::InvalidRequest, why))
}

pub(super) fn not_running(terminal: &TerminalId) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("terminal {terminal} isn't running"))
}

struct Changes(broadcast::Receiver<(u64, TerminalChange)>);

impl rrpc::FeedSource<TerminalChange> for Changes {
    async fn next(&mut self) -> rrpc::Result<Change<TerminalChange>> {
        match self.0.recv().await {
            Ok((through, value)) => Ok(Change::Value { value, through }),
            Err(broadcast::error::RecvError::Lagged(_)) => Err(Error::Lagged),
            Err(broadcast::error::RecvError::Closed) => Err(Error::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::client::ErrorCode;
    use protocol::terminal::Typed;
    use protocol::worker::terminals::TerminalTyped;
    use tokio::sync::{Notify, mpsc, watch};
    use waiting::task::for_signal;

    use super::{Running, Terminals};
    use crate::Timers;

    #[tokio::test]
    async fn a_terminal_with_too_much_still_to_take_refuses_more_and_can_still_be_stopped() {
        let terminals = Terminals::new("records".into(), "starter".into(), Timers::FOR_TESTS);
        let (to_shell, mut told) = mpsc::channel(1);
        let stop = Arc::new(Notify::new());
        let ended = watch::Sender::new(false).subscribe();
        let running = Running { number: 1, opened_at_ms: 5, to_shell, stop: stop.clone(), ended };
        terminals.inner.lock().started("t".into(), running);
        let typed = || terminals.typed(TerminalTyped { terminal: "t".into(), typed: Typed::Text { text: "x".into() } });

        let (first, second) = (typed(), typed());
        terminals.stop(&"t".into());
        for_signal("the terminal to be told to stop", stop.notified()).await;
        told.recv().await.unwrap();

        assert_eq!(first, Ok(()));
        assert_eq!(second.unwrap_err().code, ErrorCode::Unavailable);
        assert_eq!(typed(), Ok(()), "it takes more once there's room");
    }
}
