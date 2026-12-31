use std::path::Path;

use protocol::client::ApiError;
use protocol::worker::{
    AdvanceBase, ArchivedGit, CaptureArchive, NamesGitHas, NamesGitHasReply, PrepareWorkspace, RemoveWorkspace,
    RestoreWorkspace, WorktreeThere,
};

use super::super::State;
use crate::git;

pub(in super::super) async fn update_base(state: &State, asked: AdvanceBase) -> Result<(), ApiError> {
    let path = Path::new(&asked.path);
    let _alone = state.moves.alone(path).await;
    git::bases::update(&state.given(), path, &asked.update).await?;
    // A shared branch can move without touching the worktree, its index or its HEAD.
    state.base_changed.send_replace(());
    Ok(())
}

/// Makes the repository's clone first, if it's one, since a workspace is about to be made.
pub(in super::super) async fn names_git_has(state: &State, asked: NamesGitHas) -> Result<NamesGitHasReply, ApiError> {
    let (root, given) = (&state.config.workspaces_root, state.given());
    let repo = state.clones.made_for(&given, &asked.source).await?;
    let names = git::names_git_has(&given, root, &asked.repo_name, asked.folder, &repo).await?;
    Ok(NamesGitHasReply { names })
}

pub(in super::super) async fn prepare(
    state: &State,
    asked: PrepareWorkspace,
) -> Result<protocol::worker::WorkspaceReady, ApiError> {
    let PrepareWorkspace { repo_name, source, workspace_name, branch, base_ref, folder } = asked;
    let (root, given) = (&state.config.workspaces_root, state.given());
    let place = git::Place { root, repo_name: &repo_name, workspace_name: &workspace_name, folder };
    // One asked for again waits for the first, which can go on after its hub has lost the connection.
    let _alone = state.moves.alone(&place.path()).await;
    let repo = state.clones.made_for(&given, &source).await?;
    let base_ref = match base_ref {
        Some(name) if source.checkout().is_none() => Some(git::managed_base(&given, &repo, name).await?),
        other => other,
    };
    git::prepare_workspace(&given, place, &repo, &branch, base_ref.as_deref()).await
}

pub(in super::super) async fn capture_archive(state: &State, asked: CaptureArchive) -> Result<ArchivedGit, ApiError> {
    let given = state.given();
    let repo = state.clones.repository(&asked.source);
    git::capture_archived(&given, &repo, asked.force).await
}

/// When `archived` gives any, for an ephemeral workspace whose clone was destroyed on archive, makes the clone and
/// imports the saved bundle and branch refs into it first. It's read with the worktree held, so whoever asks whether
/// the worktree is there waits for that too.
pub(in super::super) async fn restore(
    state: &State,
    asked: RestoreWorkspace,
    archived: impl Future<Output = Result<Option<ArchivedGit>, ApiError>>,
) -> Result<(), ApiError> {
    let _alone = state.moves.alone(Path::new(&asked.path)).await;
    let given = state.given();
    let repo = match &archived.await? {
        Some(archived) => {
            let repo = state.clones.made_for(&given, &asked.source).await?;
            git::restore_archived(&given, &repo, archived, &asked.branch).await?;
            repo
        }
        None => state.clones.repository(&asked.source),
    };
    git::restore_workspace(&given, &repo, &asked.path, &asked.branch).await
}

/// Ends its watches first, even if it's then refused. Whoever follows them asks again.
pub(in super::super) async fn remove(state: &State, asked: RemoveWorkspace) -> Result<(), ApiError> {
    let path = Path::new(&asked.path);
    let _alone = state.moves.alone(path).await;
    state.watches.stop(path).await;
    let repo = state.clones.repository(&asked.source);
    git::remove_workspace(&state.given(), &repo, &asked, &state.config.deleter).await?;
    state.changes.forget(path);
    Ok(())
}

pub(in super::super) async fn there(state: &State, asked: WorktreeThere) -> Result<bool, ApiError> {
    let _alone = state.moves.alone(Path::new(&asked.path)).await;
    git::worktree_there(&state.given(), &asked.path).await
}
