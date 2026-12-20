use std::path::Path;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::paths::AGENTS_DIR;
use protocol::worker::{BaseImagePrepared, PrepareBaseImage, RepoSource, SetupDone};

use super::State;
use crate::{git, setup};

pub(crate) enum Setup {
    Idle,
    /// Asked for, but not started yet.
    Starting {
        stopped: bool,
    },
    Running(u32),
}

pub(crate) fn setup_requested(state: &State) {
    *state.setup.lock() = Setup::Starting { stopped: false };
}

/// Signals the script's whole group, because stopping only the shell would leave what it started. A script
/// that hasn't started yet is stopped as it starts.
pub(crate) fn stop_setup_script(state: &State) {
    match &mut *state.setup.lock() {
        // Set back to idle as soon as it has been waited on, so this can't reach a reused PID.
        Setup::Running(pid) => process::signal_group(*pid, process::Signal::Terminate),
        Setup::Starting { stopped } => *stopped = true,
        Setup::Idle => {}
    }
}

pub(crate) async fn run_setup(
    state: &Arc<State>,
    source: &RepoSource,
    path: &str,
    env: &[(String, String)],
    script: Option<String>,
) -> Result<SetupDone, ApiError> {
    let (checkout, worktree) = (source.checkout().map(Path::new), Path::new(path));
    let log = setup::setup_log_path(&state.config.state_dir);
    let _ = std::fs::remove_file(&log);
    let mut warnings = Vec::new();
    let given = state.git_environment.current();
    let settings = setup::load_settings(checkout, worktree, state.config.home.as_deref(), &mut warnings);
    let copied = setup::copy_local_files(&given, checkout, worktree, &settings, &mut warnings).await;
    for file in &copied {
        setup::append_log(&log, &format!("Copied {file}"));
    }
    for warning in &warnings {
        setup::append_log(&log, &format!("Warning: {warning}"));
    }
    let given = state.workspace_environment(worktree, &given).await.inspect_err(|e| {
        *state.setup.lock() = Setup::Idle;
        setup::append_log(&log, &e.message);
    })?;
    let Some(script) = script.or(settings.setup) else {
        *state.setup.lock() = Setup::Idle;
        return Ok(SetupDone { code: Some(0) });
    };
    setup::append_log(&log, "Running the setup script");
    // Recorded like an agent, so the provider can stop it if this worker is killed.
    let record = state.config.state_dir.join(AGENTS_DIR).join("setup.pid");
    let (tracked, for_start) = (state.setup.clone(), record.clone());
    let status = setup::run_script(&given, &script, worktree, env, &log, move |pid| {
        let mut tracked = tracked.lock();
        if matches!(*tracked, Setup::Starting { stopped: true }) {
            process::signal_group(pid, process::Signal::Terminate);
        }
        *tracked = Setup::Running(pid);
        drop(tracked);
        let _ = process::ProcessRecord::write(&for_start, pid);
    })
    .await;
    *state.setup.lock() = Setup::Idle;
    let _ = std::fs::remove_file(&record);
    let code = status?.code();
    match code {
        Some(code) => setup::append_log(&log, &format!("The setup script exited with {code}")),
        None => setup::append_log(&log, "The setup script was stopped"),
    }
    Ok(SetupDone { code })
}

pub(crate) async fn run_archive_script(
    state: &Arc<State>,
    source: &RepoSource,
    path: &str,
    env: &[(String, String)],
    script: Option<String>,
) -> Result<(), ApiError> {
    let (checkout, worktree) = (source.checkout().map(Path::new), Path::new(path));
    if !worktree.exists()
        || checkout.is_some_and(|repo| matches!(repo.try_exists(), Ok(false)))
        || worktree.read_dir().is_ok_and(|mut entries| entries.next().is_none())
    {
        return Ok(());
    }
    let settings = setup::load_settings(checkout, worktree, state.config.home.as_deref(), &mut Vec::new());
    let Some(script) = script.or(settings.archive) else { return Ok(()) };
    let log = setup::setup_log_path(&state.config.state_dir);
    setup::append_log(&log, "Running the archive script");
    let given = state.workspace_environment(worktree, &state.git_environment.current()).await?;
    let status = setup::run_script(&given, &script, worktree, env, &log, |_| {}).await?;
    if status.success() {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::NeedsForce,
        format!("the archive script failed with {:?}. Fix it, or archive with force", status.code()),
    ))
}

/// Runs the script the hub sent, which is its project's for this machine's provider. No file of the repository or of
/// the machine's user has a say in a machine that every workspace of the project starts as a copy of.
pub(crate) async fn prepare_base_image(
    state: &Arc<State>,
    asked: PrepareBaseImage,
) -> Result<BaseImagePrepared, ApiError> {
    let PrepareBaseImage { repo_name, source, script, env } = asked;
    let given = state.git_environment.current();
    let log = setup::setup_log_path(&state.config.state_dir);
    let _ = std::fs::remove_file(&log);
    let repo = state.clones.made_for(&given, &source).await?;
    let place = git::Place::of_repository(&state.config.workspaces_root, &repo_name);
    let git::BaseImageWorktree { path, base, commit, mut warnings } =
        git::make_base_image_worktree(&given, place, &repo).await?;
    warnings.extend(state.config.clis.prepare_image().await);
    for warning in &warnings {
        setup::append_log(&log, &format!("Warning: {warning}"));
    }
    let code = if let Some(script) = script {
        setup::append_log(&log, "Running the image script");
        let code = setup::run_script(&given, &script, &path, &env, &log, |_| {}).await?.code();
        match code {
            Some(code) => setup::append_log(&log, &format!("The image script exited with {code}")),
            None => setup::append_log(&log, "The image script was stopped"),
        }
        code
    } else {
        setup::append_log(&log, "The project has no image script");
        Some(0)
    };
    Ok(BaseImagePrepared { code, base_ref: base, commit, warnings })
}

pub(crate) async fn run_image(state: &Arc<State>, script: &str) -> Result<SetupDone, ApiError> {
    let given = state.git_environment.current();
    let log = setup::setup_log_path(&state.config.state_dir);
    let root = &state.config.workspaces_root;
    let _ = std::fs::remove_file(&log);
    setup::append_log(&log, "Running the image script");
    let code = setup::run_script(&given, script, root, &[], &log, |_| {}).await?.code();
    // The hub adds the failure to the build log from the status we return.
    if code == Some(0) {
        setup::append_log(&log, "The image script exited with 0");
    }
    Ok(SetupDone { code })
}
