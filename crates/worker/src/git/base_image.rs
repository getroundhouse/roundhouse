//! The worktree a base image's script builds in, which the workspace made on a copy of the image takes over, so what
//! the script built there, such as a `target/`, is the workspace's.

use std::path::{Path, PathBuf};

use process::Environment;
use protocol::client::ApiError;
use protocol::model::{BranchName, CommitId};

use super::making::{NewBranch, add_worktree, default_base, fetched, finish_add, new_branch_start};
use super::{Place, Worktrees, exists, git, git_error, git_ok, off_thread, reject_option_like};

/// A file in the worktree's own directory among git's, so it goes when the worktree does. There while the worktree is
/// a base image's, which no workspace has taken over.
const MARK: &str = "roundhouse-base-image";

pub struct BaseImageWorktree {
    pub path: PathBuf,
    /// What it was made from, such as `origin/main`.
    pub base: String,
    pub commit: CommitId,
    pub warnings: Vec<String>,
}

/// Makes a worktree where `place` says, on no branch, at the newest commit of the repository's default base, and marks
/// it as a base image's. Refused as a workspace's worktree is where something is there already.
pub async fn make_base_image_worktree(
    given: &Environment,
    place: Place<'_>,
    repo: &Path,
) -> Result<BaseImageWorktree, ApiError> {
    let path = place.path();
    if exists(&path).await {
        return Err(place.taken(&path));
    }
    let mut warnings = Vec::new();
    let (base, worktrees) = tokio::join!(default_base(given, repo), Worktrees::of(given, repo));
    let base = base?;
    reject_option_like(&base, "a base ref")?;
    let NewBranch { base, changing, commit } = fetched(given, repo, &worktrees?, base, false, &mut warnings).await?;
    let (_, added) = add_worktree(&changing, &path, &["--detach", &path.to_string_lossy(), &base]).await?;
    added.succeeded()?;
    let mark = mark_of(given, &path).await?;
    let marked = off_thread(mark.clone(), |mark| std::fs::write(mark, "")).await;
    marked.map_err(|e| git_error(format!("writing {}: {e}", mark.display())))?;
    Ok(BaseImageWorktree { path, base, commit, warnings })
}

/// Whether the worktree at `path` is a base image's that no workspace has taken over.
pub(super) async fn waits_at(given: &Environment, path: &Path) -> bool {
    match mark_of(given, path).await {
        Ok(mark) => exists(&mark).await,
        // Not a worktree at all.
        Err(_) => false,
    }
}

/// Puts the base image's worktree at `path` on a new `branch` from `base`, or from the repository's default base where
/// it's `None`, as a new worktree would be. Keeps what git doesn't track there, which is what the image's script
/// built, and drops what the script changed in the files git tracks, since a new worktree has none of that. Returns
/// the base.
pub(super) async fn take_over(
    given: &Environment,
    cwd: &Path,
    branch: &BranchName,
    base: Option<&str>,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<String, ApiError> {
    let NewBranch { base, changing, .. } = new_branch_start(given, cwd, branch, base, warnings).await?;
    // Git makes the branch only once the files are checked out, so one it refuses leaves no branch behind.
    let moved = git(given, path, &["checkout", "--force", "--no-track", "-b", branch.as_str(), &base]).await?;
    drop(changing);
    finish_add(given, cwd, path, branch, false, moved, warnings).await?;
    unmark(given, path).await?;
    Ok(base)
}

/// Puts the base image's worktree at `path` on `branch`, which the repository has, as a worktree put back from an
/// archive is. Keeps and drops what [`take_over`] does.
pub(super) async fn take_over_on(
    given: &Environment,
    repo: &Path,
    path: &Path,
    branch: &BranchName,
) -> Result<(), ApiError> {
    let changing = Worktrees::of(given, repo).await?.changing().await?;
    let moved = git(given, path, &["checkout", "--force", branch.as_str()]).await?;
    drop(changing);
    moved.succeeded()?;
    unmark(given, path).await
}

async fn unmark(given: &Environment, worktree: &Path) -> Result<(), ApiError> {
    let mark = mark_of(given, worktree).await?;
    let unmarked = off_thread(mark.clone(), std::fs::remove_file).await;
    unmarked.map_err(|e| git_error(format!("removing {}: {e}", mark.display())))
}

async fn mark_of(given: &Environment, worktree: &Path) -> Result<PathBuf, ApiError> {
    let dir = git_ok(given, worktree, &["rev-parse", "--path-format=absolute", "--git-dir"]).await?;
    Ok(PathBuf::from(dir.trim()).join(MARK))
}
