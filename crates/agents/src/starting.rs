//! Every kind of agent starts its CLI here, so each start has what its worker gives every process it starts.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process::{Environment, GroupChild, Signal};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tracing::warn;

const STOP_GRACE: Duration = Duration::from_secs(3);

use crate::{AgentError, AgentOptions};

/// `environment` goes on last, so nothing the launch set can undo it.
pub(crate) fn start(
    command: &mut Command,
    bin: &Path,
    cwd: &Path,
    environment: &Environment,
) -> Result<process::GroupChild, AgentError> {
    environment.apply(command.as_std_mut());
    process::spawn_group(command).map_err(|source| AgentError::Start {
        bin: bin.display().to_string(),
        cwd: cwd.display().to_string(),
        source,
    })
}

pub(crate) struct Launched {
    pub(crate) child: process::GroupChild,
    pub(crate) record: process::ProcessRecord,
    pub(crate) stdin: ChildStdin,
    pub(crate) stdout: ChildStdout,
    pub(crate) stderr: ChildStderr,
}

impl Launched {
    /// Failing to record it at `pid_file` is only logged, since it loses no more than the provider's way to stop it
    /// if the worker is killed.
    pub(crate) fn new(
        peer: &str,
        bin: &Path,
        mut child: process::GroupChild,
        pid_file: Option<&Path>,
    ) -> Result<Self, AgentError> {
        let pid = child.id().unwrap_or_default();
        let record = process::ProcessRecord::capture(pid);
        if let Some(path) = pid_file
            && let Err(error) = record.save(path)
        {
            warn!(
                name: "agent.process_unrecorded",
                peer,
                pid,
                path = %path.display(),
                %error,
                "Couldn't record a process, so it's left running if the worker is killed"
            );
        }
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(AgentError::NoPipes { bin: bin.display().to_string() });
        };
        Ok(Launched { child, record, stdin, stdout, stderr })
    }
}

/// A command for `bin` in `cwd` with its input and output piped, in a new process group, so a stop reaches
/// everything it starts and a signal to the hub's terminal doesn't reach it directly.
pub(crate) fn piped(bin: &Path, cwd: &Path) -> Command {
    let mut command = Command::new(bin);
    command.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    command
}

/// `peer` runs under the login on its worker's machine, so a login in `options` is refused.
pub(crate) fn start_piped(
    peer: &'static str,
    bin: &Path,
    args: &[&str],
    cwd: &Path,
    env: &[(String, String)],
    options: &AgentOptions,
) -> Result<Launched, AgentError> {
    if options.login.is_some() {
        return Err(AgentError::Refused(format!("{peer} uses the login on its worker's machine")));
    }
    let mut command = piped(bin, cwd);
    command.args(args).envs(env.iter().map(|(key, value)| (key, value)));
    let child = start(&mut command, bin, cwd, &options.environment)?;
    Launched::new(peer, bin, child, options.pid_file.as_deref())
}

/// Stops `child`'s process group and awaits exit. With `eof_grace`, waits briefly for a clean exit before signaling.
pub(crate) async fn stop_and_reap(child: &mut GroupChild, pid: u32, eof_grace: Option<Duration>) {
    if let Some(grace) = eof_grace
        && tokio::time::timeout(grace, child.wait()).await.is_ok()
    {
        return;
    }
    if pid != 0 {
        process::signal_group(pid, Signal::Terminate);
    }
    if tokio::time::timeout(STOP_GRACE, child.wait()).await.is_err() {
        if pid != 0 {
            process::signal_group(pid, Signal::Kill);
        }
        let _ = child.wait().await;
    }
}
