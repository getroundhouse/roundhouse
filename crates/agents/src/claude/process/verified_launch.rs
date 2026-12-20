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
        let seed = recovery.seed.as_ref().map(tempfile::NamedTempFile::path);
        let raw = super::launch::launch(bin, spec, resume, options, tap, seed)?;
        let mut stderr = JoinSet::new();
        stderr.spawn(crate::stdio::read_stderr(raw.stderr).in_current_span());
        let mut launched = Launched {
            child: raw.child,
            // With no record, which a guard removes as it's dropped, since the run's lasts until the run ends, when
            // `RunFiles` removes it.
            group: GroupGuard::new(raw.record.pid, None),
            record: raw.record,
            stdin: raw.stdin,
            stdout: Output::new(raw.stdout),
            stderr,
        };
        let checked = login_check::initialize(
            &mut launched.stdin,
            &mut launched.stdout,
            options.login.as_ref(),
            options.questions.enabled(),
        )
        .await;
        let error = match checked {
            Ok(()) => return Ok(launched),
            Err(error) => error,
        };
        drop(launched.group);
        let _ = launched.child.wait().await;
        let stderr = super::supervise::drain_errors(launched.stderr, options.drain_grace).await;
        if let Some(corrected) = recovery.correct(spec, options, &stderr, output).await? {
            resume = corrected;
            continue;
        }
        return Err(error);
    }
}
