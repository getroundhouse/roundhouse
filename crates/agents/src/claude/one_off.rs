use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use process::{Environment, GroupGuard};
use protocol::model::AgentLogin;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::process::start;
use crate::{AgentError, CallFailed};

pub(super) struct OneOff<'a> {
    pub(super) bin: &'a Path,
    /// Decides whose project settings it reads.
    pub(super) cwd: &'a Path,
    pub(super) args: Vec<String>,
    /// Closed once written.
    pub(super) stdin: &'a [u8],
    pub(super) timeout: Duration,
    /// Where its pid is written, so the provider can stop it if the worker is killed.
    pub(super) pid_file: Option<PathBuf>,
    pub(super) login: Option<&'a AgentLogin>,
    pub(super) verify_login: bool,
    pub(super) environment: &'a Environment,
}

/// How it exited is for the caller to judge. Dropping the future stops the call and everything it started.
pub(super) async fn run(call: OneOff<'_>) -> Result<Output, AgentError> {
    match run_until(call, std::future::pending::<std::convert::Infallible>()).await {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Like [`run`], stopping early when `stop` resolves and awaiting CLI process exit before returning.
pub(super) async fn run_until<T>(
    call: OneOff<'_>,
    stop: impl std::future::Future<Output = T>,
) -> Result<Result<Output, AgentError>, T> {
    let mut stop = std::pin::pin!(stop);
    let mut child = tokio::select! {
        biased;
        stopped = &mut stop => return Err(stopped),
        started = async {
            let mut command = crate::starting::piped(call.bin, call.cwd);
            command.args(&call.args);
            start(&mut command, call.bin, call.cwd, call.login, call.environment)
        } => match started {
            Ok(child) => child,
            Err(error) => return Ok(Err(error)),
        },
    };
    let pid = child.id().unwrap_or_default();
    let running = GroupGuard::new(pid, call.pid_file.clone());
    let outcome = tokio::select! {
        biased;
        stopped = &mut stop => Err(stopped),
        result = tokio::time::timeout(call.timeout, collect(&mut child, &call)) => {
            Ok(result.map_err(|_| AgentError::from(CallFailed::TimedOut(call.timeout))).and_then(|r| r))
        }
    };
    if !matches!(outcome, Ok(Ok(_))) {
        crate::starting::stop_and_reap(&mut child, pid, None).await;
    }
    running.finished();
    outcome
}

/// Drain both pipes while writing, so an early burst cannot block a prompt or its login check.
async fn collect(child: &mut process::GroupChild, call: &OneOff<'_>) -> Result<Output, AgentError> {
    let mut stdin = child.stdin.take().ok_or_else(|| AgentError::NoPipes { bin: call.bin.display().to_string() })?;
    let stdout = child.stdout.take().ok_or_else(|| AgentError::NoPipes { bin: call.bin.display().to_string() })?;
    let mut stdout = super::login_check::Output::new(stdout);
    let mut stderr = child.stderr.take().ok_or_else(|| AgentError::NoPipes { bin: call.bin.display().to_string() })?;
    let mut reading_errors = tokio::task::JoinSet::new();
    reading_errors.spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.map(|_| bytes)
    });
    if call.verify_login
        && let Some(login) = call.login
    {
        super::login_check::verify(&mut stdin, &mut stdout, login).await?;
    }
    let writing = async move {
        let written = stdin.write_all(call.stdin).await;
        drop(stdin);
        written
    };
    let reading = async move {
        let mut bytes = Vec::new();
        stdout.read_all(&mut bytes).await.map(|_| bytes)
    };
    let (written, status, stdout) = tokio::join!(writing, child.wait(), reading);
    let status = status.map_err(CallFailed::Io)?;
    if status.success() {
        written.map_err(CallFailed::Io)?;
    }
    let stderr = reading_errors
        .join_next()
        .await
        .ok_or(AgentError::Exited)?
        .map_err(|_| AgentError::Exited)?
        .map_err(CallFailed::Io)?;
    Ok::<_, AgentError>(Output { status, stdout: stdout.map_err(CallFailed::Io)?, stderr })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// More than a pipe holds, so a write that waits for the other end to read would wait forever.
    const MORE_THAN_A_PIPE: usize = 1024 * 1024;

    async fn shell(script: &str, stdin: &[u8]) -> Result<Output, AgentError> {
        let args = vec!["-c".to_string(), script.to_string()];
        let timeout = Duration::from_secs(20);
        let bin = Path::new("/bin/sh");
        let environment = &Environment::NONE;
        let cwd = Path::new("/");
        run(OneOff { bin, cwd, args, stdin, timeout, pid_file: None, login: None, verify_login: false, environment })
            .await
    }

    #[tokio::test]
    async fn a_call_that_prints_a_lot_before_it_reads_gets_all_it_was_given() {
        let script = format!("head -c {MORE_THAN_A_PIPE} /dev/zero; wc -c | tr -d ' '");

        let output = shell(&script, &vec![b'x'; MORE_THAN_A_PIPE]).await.unwrap();

        assert!(output.status.success());
        let (printed, counted) = output.stdout.split_at(MORE_THAN_A_PIPE);
        assert!(printed.iter().all(|byte| *byte == 0));
        assert_eq!(String::from_utf8_lossy(counted).trim(), MORE_THAN_A_PIPE.to_string(), "every byte of stdin");
    }

    /// Such as a CLI refusing its flags before it reads anything, which says why, where a broken pipe wouldn't.
    #[tokio::test]
    async fn a_call_that_fails_without_reading_says_why() {
        let output = shell("echo 'unknown option' >&2; exit 1", &vec![b'x'; MORE_THAN_A_PIPE]).await.unwrap();

        assert!(!output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stderr).trim(), "unknown option");
    }
}
