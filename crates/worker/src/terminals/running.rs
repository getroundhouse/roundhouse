use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::paths;
use protocol::terminal::{
    MOST_KEPT_POINTS, TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalSize, TerminalTextReply, Typed,
};
use protocol::worker::{
    RunningTerminal, RunningTerminalsReply, TerminalBounds, TerminalFit, TerminalRows, TerminalStart, TerminalText,
    TerminalTyped, TerminalWatch,
};
use tokio::sync::{mpsc, oneshot, watch};

use super::shell::{self, Asked};
use crate::Timers;
use crate::serve::{HubConnection, Outbox};

pub(crate) struct Terminals {
    inner: Arc<Mutex<Inner>>,
    /// One start at a time, outside `inner`'s lock since it opens a PTY and starts a shell, and none while the worker
    /// decides what to stop.
    starting: tokio::sync::Mutex<()>,
    outbox: Arc<Outbox>,
    process_records_dir: PathBuf,
    /// What starts a shell on its PTY, as `worker::Config` says.
    pty_starter: PathBuf,
    timers: Timers,
}

#[derive(Default)]
struct Inner {
    running: HashMap<TerminalId, Running>,
    /// Numbers each start, so one that ends can't let go of another started with its ID.
    started: u64,
    /// Set once the worker is stopping, so a start can't add a terminal after it has decided what to stop.
    closed: bool,
}

pub(super) struct Running {
    pub(super) number: u64,
    pub(super) opened_at_ms: i64,
    pub(super) to_shell: mpsc::UnboundedSender<ToShell>,
    /// True once its shell has ended and the hub has been sent that.
    pub(super) ended: watch::Receiver<bool>,
}

/// Handled on the terminal's thread in order with what its program writes.
pub(super) enum ToShell {
    Fit(TerminalFit, oneshot::Sender<Result<TerminalFitReply, ApiError>>),
    Typed(Typed),
    Asked(Asked),
    Watch(Option<HubConnection>),
    Stop,
}

/// Lets go of a terminal however its thread ends, so nothing lists it or waits on it after.
pub(super) struct Ending {
    inner: Arc<Mutex<Inner>>,
    terminal: TerminalId,
    pub(super) number: u64,
    pub(super) ended: watch::Sender<bool>,
}

impl Ending {
    /// Takes the terminal out of what's running, so the worker no longer lists it before the hub hears it ended.
    pub(super) fn forget(&self) {
        let mut inner = self.inner.lock();
        if inner.running.get(&self.terminal).is_some_and(|running| running.number == self.number) {
            inner.running.remove(&self.terminal);
        }
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.forget();
        self.ended.send_replace(true);
    }
}

impl Terminals {
    pub(crate) fn new(outbox: Arc<Outbox>, process_records_dir: PathBuf, pty_starter: PathBuf, timers: Timers) -> Self {
        let inner = Arc::new(Mutex::new(Inner::default()));
        Self { inner, starting: tokio::sync::Mutex::new(()), outbox, process_records_dir, pty_starter, timers }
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
        let (inner, outbox, timers) = (self.inner.clone(), self.outbox.clone(), self.timers);
        let (records_dir, pty_starter) = (self.process_records_dir.clone(), self.pty_starter.clone());
        // Opening a PTY and starting a shell block, so not on one of the runtime's threads. Serving it is there too,
        // since a terminal's thread that can't start drops its runtime where it was started from, which mustn't be one
        // of them.
        let started = tokio::task::spawn_blocking(move || {
            let (running, serving) = shell::start(start, &records_dir, &pty_starter, timers, &given, ending, outbox)?;
            inner.lock().running.insert(terminal, running);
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

    pub(crate) fn watch(&self, watch: TerminalWatch, hub: Option<HubConnection>) -> Result<(), ApiError> {
        let TerminalWatch { terminal, watching } = watch;
        self.tell(&terminal, ToShell::Watch(hub.filter(|_| watching)))
    }

    pub(crate) async fn rows(&self, asked: TerminalRows) -> Result<TerminalRowsReply, ApiError> {
        let terminal = asked.terminal.clone();
        self.ask(&terminal, |reply| Asked::Rows(asked, reply)).await
    }

    pub(crate) async fn bounds(&self, asked: TerminalBounds) -> Result<TerminalBoundsReply, ApiError> {
        let terminal = asked.terminal.clone();
        self.ask(&terminal, |reply| Asked::Bounds(asked, reply)).await
    }

    pub(crate) async fn text(&self, asked: TerminalText) -> Result<TerminalTextReply, ApiError> {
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

    /// Ends the shell and the job it runs in front, and waits until the hub has been sent that it ended.
    pub(crate) async fn stop(&self, terminal: &TerminalId) {
        let ended = {
            let inner = self.inner.lock();
            let Some(running) = inner.running.get(terminal) else { return };
            let _ = running.to_shell.send(ToShell::Stop);
            running.ended.clone()
        };
        wait_for(ended).await;
    }

    /// Keep new shells out until the move finishes. A refused removal leaves the workspace open,
    /// so unlike worker shutdown this must let terminals start again.
    pub(crate) async fn pause_for_removal(&self) -> tokio::sync::MutexGuard<'_, ()> {
        let starting = self.starting.lock().await;
        self.stop_running().await;
        starting
    }

    /// Lets no more start.
    pub(crate) async fn stop_all(&self) {
        let _starting = self.starting.lock().await;
        self.inner.lock().closed = true;
        self.stop_running().await;
    }

    /// Called with the start lock held, so a shell already starting is stopped with the rest.
    async fn stop_running(&self) {
        let mut stopping = Vec::new();
        {
            let inner = self.inner.lock();
            for running in inner.running.values() {
                let _ = running.to_shell.send(ToShell::Stop);
                stopping.push(running.ended.clone());
            }
        }
        // All at once, so this takes as long as the slowest.
        for ended in stopping {
            wait_for(ended).await;
        }
    }

    pub(crate) fn running(&self) -> RunningTerminalsReply {
        let inner = self.inner.lock();
        let listed = inner.running.iter().map(|(terminal, running)| RunningTerminal {
            terminal: terminal.clone(),
            opened_at_ms: running.opened_at_ms,
        });
        RunningTerminalsReply { terminals: listed.collect() }
    }

    fn tell(&self, terminal: &TerminalId, told: ToShell) -> Result<(), ApiError> {
        let inner = self.inner.lock();
        let running = inner.running.get(terminal).ok_or_else(|| not_running(terminal))?;
        running.to_shell.send(told).map_err(|_| not_running(terminal))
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

async fn wait_for(mut ended: watch::Receiver<bool>) {
    let _ = ended.wait_for(|ended| *ended).await;
}

fn not_running(terminal: &TerminalId) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("terminal {terminal} isn't running"))
}
