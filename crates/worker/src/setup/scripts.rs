use std::path::{Path, PathBuf};
use std::process::Stdio;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use tokio::process::Command;
use tracing::warn;

/// One that can't run says why in `log` too, where a person reads what went wrong.
pub async fn run_script(
    given: &Environment,
    script: &str,
    worktree: &Path,
    env: &[(String, String)],
    log: &Path,
    on_start: impl FnOnce(u32),
) -> Result<std::process::ExitStatus, ApiError> {
    let ran = run_in_bash(given, script, worktree, env, log, on_start).await;
    if let Err(e) = &ran {
        append_log(log, &e.message);
    }
    ran
}

async fn run_in_bash(
    given: &Environment,
    script: &str,
    worktree: &Path,
    env: &[(String, String)],
    log: &Path,
    on_start: impl FnOnce(u32),
) -> Result<std::process::ExitStatus, ApiError> {
    let failed = |e: std::io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't run the script: {e}"));
    let bash = crate::bash::find(given).await?;
    let out = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(failed)?;
    let err = out.try_clone().map_err(failed)?;
    let mut command = Command::new(bash);
    command
        .args(["-c", script])
        .current_dir(worktree)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .kill_on_drop(true);
    process::own_group(command.as_std_mut());
    given.apply(command.as_std_mut());
    let mut child = command.spawn().map_err(failed)?;
    if let Some(pid) = child.id() {
        on_start(pid);
    }
    child.wait().await.map_err(failed)
}

pub fn append_log(log: &Path, line: &str) {
    use std::io::Write as _;
    if let Err(e) =
        std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| writeln!(f, "{line}"))
    {
        warn!(name: "setup.log_unwritten", path = %log.display(), error = %e, "Couldn't write to the setup log");
    }
}

/// In the worker's state directory rather than the worktree, where git would see it.
pub fn setup_log_path(state_dir: &Path) -> PathBuf {
    state_dir.join("setup.log")
}

/// The end of the log, because a long install prints far more than anyone reads.
pub fn read_log_tail(log: &Path, max_bytes: u64) -> String {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let Ok(mut file) = std::fs::File::open(log) else { return String::new() };
    let length = file.metadata().map_or(0, |m| m.len());
    if length > max_bytes {
        let _ = file.seek(SeekFrom::Start(length - max_bytes));
    }
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    String::from_utf8_lossy_owned(bytes)
}
