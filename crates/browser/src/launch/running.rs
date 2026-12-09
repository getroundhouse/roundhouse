use std::ffi::OsStr;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use process::{Signal, signal_group, start_piped};
use serde_json::{Value, json};
use tokio::sync::watch;
use tracing::debug;

use super::switches::{CRASH_REPORTS_AT, crash_reports, switches};
use crate::client::{Client, CommandError, Events};

/// Long enough for a first start on a busy machine, which a Mac checks a new program before.
pub(super) const START_LIMIT: Duration = Duration::from_secs(60);
/// Chrome closes in well under a second, and one that hasn't by then is ended.
const CLOSE_LIMIT: Duration = Duration::from_secs(10);
/// A process ended with SIGKILL, or by Windows, goes at once.
pub(super) const ENDED_LIMIT: Duration = Duration::from_secs(5);

/// One Chrome process started, and its pipe. Dropping it ends the process and everything it started.
pub(super) struct Running {
    client: Arc<Client>,
    pid: u32,
    exited: watch::Receiver<bool>,
}

/// Why a build didn't start, which counts against the build, so the one before it is started instead.
#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("couldn't start {program}: {source}")]
    Spawn { program: String, source: std::io::Error },
    /// It exited, or didn't answer in time, before it said what it is.
    #[error("it didn't answer as it started: {0}")]
    Unanswered(#[from] CommandError),
    /// Every Chrome says one, so a build that doesn't isn't one.
    #[error("it didn't say its user agent")]
    NoUserAgent,
}

impl Running {
    /// Starts `program`, and returns once it has said what it is, as `Browser.getVersion` says it.
    pub(super) async fn start(
        program: &Path,
        profile: &Path,
        user_agent: Option<&str>,
        stderr: Option<File>,
    ) -> Result<(Self, Events, Value), LaunchError> {
        let reports = crash_reports(profile);
        let added = [(OsStr::new(CRASH_REPORTS_AT), reports.as_os_str())];
        let spawned = start_piped(program, |pipes| switches(profile, user_agent, pipes), &added, stderr);
        let (child, pipes) =
            spawned.map_err(|source| LaunchError::Spawn { program: program.display().to_string(), source })?;
        let (client, events) = Client::over(pipes.from_program, pipes.to_program);
        let pid = child.id();
        let (exits, exited) = watch::channel(false);
        std::thread::spawn(move || {
            let status = child.wait();
            debug!(name: "browser.exited", pid, ?status, "The browser exited");
            exits.send_replace(true);
        });
        let running = Self { client: Arc::new(client), pid, exited };
        let version = running.client.send("Browser.getVersion", json!({}), None, START_LIMIT).await?;
        Ok((running, events, version))
    }

    pub(super) fn client(&self) -> &Arc<Client> {
        &self.client
    }

    pub(super) fn id(&self) -> u32 {
        self.pid
    }

    /// Returns once the process has exited.
    pub(super) async fn exited(&mut self) {
        // The sender goes only once it has said so.
        let _ = self.exited.wait_for(|exited| *exited).await;
    }

    /// Asks Chrome to close, and ends it and what it started if it doesn't in time.
    pub(super) async fn stop(mut self) {
        let _ = self.client.send("Browser.close", json!({}), None, CLOSE_LIMIT).await;
        if tokio::time::timeout(CLOSE_LIMIT, self.exited()).await.is_err() {
            signal_group(self.pid, Signal::Kill);
            let _ = tokio::time::timeout(ENDED_LIMIT, self.exited()).await;
        }
    }
}

impl Drop for Running {
    /// Once the process is gone, its PID can be another's.
    fn drop(&mut self) {
        if !*self.exited.borrow() {
            signal_group(self.pid, Signal::Kill);
        }
    }
}
