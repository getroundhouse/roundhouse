//! A process with a hub login is checked before anything can submit or replay a prompt.

use std::path::Path;

use process::GroupGuard;
use protocol::worker::AgentSpec;
use tokio::process::ChildStdin;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::Tap;
use super::recovery::Recovery;
use crate::claude::login_check::{self, Output};
use crate::{AgentError, AgentOptions, AgentOutput};

pub(super) struct Launched {
    pub(super) child: process::GroupChild,
    pub(super) record: process::ProcessRecord,
    /// Kills the CLI's group if dropped before the run holds its pid, so a start that's cancelled or stopped leaves
    /// nothing running.
    pub(super) group: GroupGuard,
    pub(super) stdin: ChildStdin,
    pub(super) stdout: Output,
    pub(super) stderr: JoinSet<Vec<String>>,
}

impl Launched {
    pub(super) fn start(
        bin: &Path,
        spec: &AgentSpec,
        resume: bool,
        options: &AgentOptions,
        tap: Option<&Tap>,
        recovery: &Recovery,
    ) -> Result<Self, AgentError> {
        let seed = recovery.seed.as_ref().map(tempfile::NamedTempFile::path);
        let raw = super::launch::launch(bin, spec, resume, options, tap, seed)?;
        let mut stderr = JoinSet::new();
        stderr.spawn(crate::stdio::read_stderr(raw.stderr).in_current_span());
        Ok(Self {
            child: raw.child,
            // With no record, which a guard removes as it's dropped, since the run's lasts until the run ends, when
            // `RunFiles` removes it.
            group: GroupGuard::new(raw.record.pid, None),
            record: raw.record,
            stdin: raw.stdin,
            stdout: Output::new(raw.stdout),
            stderr,
        })
    }

    pub(super) async fn verify(&mut self, options: &AgentOptions) -> Result<(), AgentError> {
        login_check::initialize(&mut self.stdin, &mut self.stdout, options.login.as_ref(), options.questions.enabled())
            .await
    }
}

pub(super) async fn launch(
    bin: &Path,
    spec: &AgentSpec,
    mut resume: bool,
    options: &AgentOptions,
    tap: Option<&Tap>,
    output: &mpsc::Sender<AgentOutput>,
    recovery: &mut Recovery,
) -> Result<Launched, AgentError> {
    loop {
        let mut launched = Launched::start(bin, spec, resume, options, tap, recovery)?;
        let error = match launched.verify(options).await {
            Ok(()) => return Ok(launched),
            Err(error) => error,
        };
        drop(launched.group);
        let waited = launched.child.wait().await;
        // Another could open the conversation alongside one that may still be running.
        if crate::run::ended(waited, launched.child).is_none() {
            return Err(error);
        }
        let stderr = super::supervise::drain_errors(launched.stderr, options.drain_grace).await;
        if let Some(corrected) = recovery.correct(spec, &stderr, output).await? {
            resume = corrected;
            continue;
        }
        return Err(error);
    }
}
