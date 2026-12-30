use std::path::Path;
use std::process::ExitStatus;
use std::sync::OnceLock;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::paths::AGENTS_DIR;
use protocol::worker::setup::{SetupOutcome, SetupWorkspace};
use tokio::sync::watch;
use tokio::time::Instant;

use super::super::super::State;
use crate::setup;

/// Time for a script asked to stop to clean up, before its group is killed.
pub(super) const STOP_GRACE: Duration = Duration::from_secs(3);
#[cfg(unix)]
const STILL_RUNNING_EVERY: Duration = Duration::from_millis(50);

/// Copies the local files the settings name, then runs the script, saying what it does in the log.
pub(super) async fn set_up(
    state: &State,
    request: SetupWorkspace,
    stopping: watch::Receiver<bool>,
) -> Result<SetupOutcome, ApiError> {
    let SetupWorkspace { script, source, path, env } = request;
    let (checkout, worktree) = (source.checkout().map(Path::new), Path::new(&path));
    let log = setup::setup_log_path(&state.config.state_dir);
    let _ = std::fs::remove_file(&log);
    let mut warnings = Vec::new();
    let given = state.given();
    let settings = setup::load_settings(checkout, worktree, state.config.home.as_deref(), &mut warnings);
    let copied = setup::copy_local_files(&given, checkout, worktree, &settings, &mut warnings).await;
    for file in &copied {
        setup::append_log(&log, &format!("Copied {file}"));
    }
    for warning in &warnings {
        setup::append_log(&log, &format!("Warning: {warning}"));
    }
    let Some(script) = script.or(settings.setup) else { return Ok(SetupOutcome::Exited(0)) };
    // Recorded like an agent, so the provider can stop it if this worker is killed.
    let record = state.config.state_dir.join(AGENTS_DIR).join("setup.pid");
    setup::append_log(&log, "Running the setup script");
    let leader = OnceLock::new();
    let script = setup::run_script(&given, &script, worktree, &env, &log, |pid| {
        let _ = leader.set(pid);
        let _ = process::ProcessRecord::write(&record, pid);
    });
    let outcome = until_stopped(script, &leader, stopping, STOP_GRACE).await;
    let _ = std::fs::remove_file(&record);
    let outcome = outcome?;
    match &outcome {
        SetupOutcome::Exited(code) => setup::append_log(&log, &format!("The setup script exited with {code}")),
        SetupOutcome::Stopped | SetupOutcome::Failed(_) => setup::append_log(&log, "The setup script was stopped"),
    }
    Ok(outcome)
}

/// Runs `script`, whose process group `leader` leads once it has started. What it leaves running when it ends by itself
/// is the person's. Once it's asked to stop, nothing in its group is left.
pub(super) async fn until_stopped(
    script: impl Future<Output = Result<ExitStatus, ApiError>>,
    leader: &OnceLock<u32>,
    mut stopping: watch::Receiver<bool>,
    grace: Duration,
) -> Result<SetupOutcome, ApiError> {
    let ended = |status: ExitStatus| status.code().map_or(SetupOutcome::Stopped, SetupOutcome::Exited);
    let mut script = std::pin::pin!(script);
    tokio::select! {
        biased;
        // The run keeps the sender until it ends, or another run takes its place, which only happens once it has.
        _ = stopping.wait_for(|stopping| *stopping) => {}
        ran = &mut script => return ran.map(ended),
    }
    // Asked before it started, so it never does.
    let Some(&leader) = leader.get() else { return Ok(SetupOutcome::Stopped) };
    process::signal_group(leader, process::Signal::Terminate);
    let kill_at = Instant::now() + grace;
    let ran = if let Ok(ran) = tokio::time::timeout_at(kill_at, &mut script).await {
        ran
    } else {
        process::signal_group(leader, process::Signal::Kill);
        script.await
    };
    group_gone(leader, kill_at).await;
    ran.map(ended)
}

/// Returns once nothing is left in a group whose leader has exited, killing it from `kill_at` on.
#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "the pace a group that outlasted its leader is looked at again")]
async fn group_gone(leader: u32, kill_at: Instant) {
    while process::group_running(leader) {
        if Instant::now() >= kill_at {
            process::signal_group(leader, process::Signal::Kill);
        }
        tokio::time::sleep(STILL_RUNNING_EVERY).await;
    }
}

/// Every signal ends the whole group at once.
#[cfg(windows)]
#[expect(clippy::unused_async, reason = "matches the Unix function that waits for the group to exit")]
async fn group_gone(_leader: u32, _kill_at: Instant) {}
