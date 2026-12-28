use std::path::Path;

use protocol::client::ApiError;
use protocol::paths::AGENTS_DIR;
use protocol::worker::{ArchiveScript, BaseImagePrepared, ImageScriptEnded, PrepareBaseImage};

use super::State;
use crate::{git, setup};

/// Returns the script's exit code, which is 0 where there's nothing to run and `None` if a signal ended it.
pub(super) async fn run_archive_script(state: &State, asked: &ArchiveScript) -> Result<Option<i32>, ApiError> {
    let ArchiveScript { script, source, path, env } = asked;
    let (checkout, worktree) = (source.checkout().map(Path::new), Path::new(path));
    if !worktree.exists()
        || checkout.is_some_and(|repo| matches!(repo.try_exists(), Ok(false)))
        || worktree.read_dir().is_ok_and(|mut entries| entries.next().is_none())
    {
        return Ok(Some(0));
    }
    let settings = setup::load_settings(checkout, worktree, state.config.home.as_deref(), &mut Vec::new());
    let Some(script) = script.as_ref().or(settings.archive.as_ref()) else { return Ok(Some(0)) };
    let log = setup::setup_log_path(&state.config.state_dir);
    setup::append_log(&log, "Running the archive script");
    let given = state.git_environment.current();
    // Recorded like an agent, so the provider can stop it if this worker is killed.
    let record = state.config.state_dir.join(AGENTS_DIR).join("archive.pid");
    let ran = setup::run_script(&given, script, worktree, env, &log, |pid| {
        let _ = process::ProcessRecord::write(&record, pid);
    });
    let ran = ran.await;
    let _ = std::fs::remove_file(&record);
    Ok(ran?.code())
}

pub(crate) async fn prepare_base_image(state: &State, asked: PrepareBaseImage) -> Result<BaseImagePrepared, ApiError> {
    let PrepareBaseImage { repo_name, source } = asked;
    let given = state.git_environment.current();
    let log = setup::setup_log_path(&state.config.state_dir);
    let _ = std::fs::remove_file(&log);
    let repo = state.clones.made_for(&given, &source).await?;
    let place = git::Place::of_repository(&state.config.workspaces_root, &repo_name);
    let git::BaseImageWorktree { commit, mut warnings, .. } =
        git::make_base_image_worktree(&given, place, &repo).await?;
    warnings.extend(state.config.clis.prepare_image().await);
    for warning in &warnings {
        setup::append_log(&log, &format!("Warning: {warning}"));
    }
    Ok(BaseImagePrepared { commit, warnings })
}

/// Runs the script the hub sent, which is its project's for this machine's provider. No file of the repository or of
/// the machine's user has a say in a machine that every workspace of the project starts as a copy of.
pub(crate) async fn run_image(state: &State, script: &str) -> Result<ImageScriptEnded, ApiError> {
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
    Ok(ImageScriptEnded { code })
}
