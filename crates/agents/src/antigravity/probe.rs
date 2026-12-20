use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process::{GroupChild, GroupGuard};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{AgentError, AgentOptions, CallFailed};

const ACCOUNT_WAIT: Duration = Duration::from_secs(15);

/// Cancelling `run` drops its group guard and kills the CLI. Keep the child here so a caller that
/// has to wait for the process to exit before returning can still reap it.
#[derive(Default)]
pub(super) struct Probe {
    child: Option<GroupChild>,
}

impl Probe {
    pub(super) async fn reap(self) {
        if let Some(mut child) = self.child {
            let _ = child.wait().await;
        }
    }

    /// `env` goes on before the environment in `options`, as it does for a conversation.
    pub(super) async fn run(
        &mut self,
        bin: &Path,
        cwd: &Path,
        env: &[(String, String)],
        options: &AgentOptions,
        args: &[&str],
    ) -> Result<(std::process::ExitStatus, String, String), AgentError> {
        let mut command = Command::new(bin);
        command
            .args(args)
            .envs(env.iter().map(|(key, value)| (key, value)))
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = self.child.insert(crate::starting::start(&mut command, bin, cwd, &options.environment)?);
        let pid = child.id().unwrap_or_default();
        let guard = GroupGuard::new(pid, options.pid_file.clone());
        let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(AgentError::NoPipes { bin: bin.display().to_string() });
        };
        let collect = async {
            let mut out_buf = Vec::new();
            let mut err_buf = Vec::new();
            let (out_res, err_res, wait_res) =
                tokio::join!(stdout.read_to_end(&mut out_buf), stderr.read_to_end(&mut err_buf), child.wait());
            out_res.map_err(CallFailed::Io)?;
            err_res.map_err(CallFailed::Io)?;
            let status = wait_res.map_err(CallFailed::Io)?;
            Ok::<_, CallFailed>((
                status,
                String::from_utf8_lossy(&out_buf).into_owned(),
                String::from_utf8_lossy(&err_buf).into_owned(),
            ))
        };
        let result =
            tokio::time::timeout(ACCOUNT_WAIT, collect).await.map_err(|_| CallFailed::TimedOut(ACCOUNT_WAIT))??;
        guard.finished();
        Ok(result)
    }
}
