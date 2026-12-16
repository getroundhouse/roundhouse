use std::path::Path;
use std::time::Duration;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{BranchName, CommitId};
use protocol::worker::WorkspaceReady;

use super::removal::locked_part_made;
use super::{
    Changing, GitOutput, Place, Worktrees, base_image, branches, commit_of, exists, git, git_error,
    no_branch_in_the_way, off_thread, ref_exists, reject_option_like, valid_branch_name,
};

/// Long enough for a fetch over a slow connection, and short enough that a hung remote doesn't stall making a worktree.
pub(super) const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

pub async fn prepare_workspace(
    given: &Environment,
    place: Place<'_>,
    repo: &Path,
    branch: &BranchName,
    base_ref: Option<&str>,
) -> Result<WorkspaceReady, ApiError> {
    let path = place.path();
    valid_branch_name(given, repo, branch).await?;
    let mut warnings = Vec::new();
    let base = if !exists(&path).await {
        make_on_new_branch(given, repo, branch, base_ref, &path, &mut warnings).await?
    } else if base_image::waits_at(given, &path).await {
        base_image::take_over(given, repo, branch, base_ref, &path, &mut warnings).await?
    } else {
        return Err(place.taken(&path));
    };
    let branches = branches::read_now(given, &path).await.ok();
    let path = path.to_string_lossy().into_owned();
    Ok(WorkspaceReady { path, branch: branch.clone(), base_ref: base, warnings, branches })
}

/// Makes a worktree at `path` on a new `branch` from `base`, or from the repository's default base where it's `None`.
/// Takes a worktree git made anyway for made, with a warning, and deletes `branch` if git made it and failed without
/// making the worktree. Returns the base.
pub(super) async fn make_on_new_branch(
    given: &Environment,
    cwd: &Path,
    branch: &BranchName,
    base: Option<&str>,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<String, ApiError> {
    let NewBranch { base, commit, changing } = new_branch_start(given, cwd, branch, base, warnings).await?;
    // --no-track: otherwise a branch made from origin/main tracks it, and a bare `git push` or `git pull` there acts
    // on main. From `base` by name so the branch's reflog records which remote branch it started from.
    let args = ["--no-track", "-b", branch.as_str(), &path.to_string_lossy(), &base];
    let (was_there, added) = add_worktree(&changing, path, &args).await?;
    let branch_taken = added.stderr.contains("a branch named");
    let settled = finish_add(given, cwd, path, branch, was_there, added, warnings).await;
    // Git makes the branch before it looks at the path or checks files out, so it's there unless git refused the
    // branch itself. Deleted only at the commit it was made at, so one moved since stays.
    if settled.is_err() && !branch_taken {
        let _ = git(given, cwd, &["update-ref", "-d", &format!("refs/heads/{branch}"), commit.as_str()]).await;
    }
    settled.map(|()| base)
}

/// What a new branch starts from, settled before anything is made, with the hold on the repository's worktrees to make
/// it under.
pub(super) struct NewBranch {
    pub(super) base: String,
    pub(super) commit: CommitId,
    pub(super) changing: Changing,
}

/// Refuses a `branch` git can't have beside what's there, and fetches `base`, or the repository's default base where
/// it's `None`.
pub(super) async fn new_branch_start(
    given: &Environment,
    cwd: &Path,
    branch: &BranchName,
    base: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<NewBranch, ApiError> {
    let use_default = base.is_none();
    let base = async {
        match base {
            Some(base) => Ok(base.to_string()),
            None => default_base(given, cwd).await,
        }
    };
    // Side by side, since none of them changes anything. Their answers are taken in this order, so which refuses
    // doesn't depend on which git finishes first.
    let (base, clear, worktrees) =
        tokio::join!(base, no_branch_in_the_way(given, cwd, branch), Worktrees::of(given, cwd));
    let base = base?;
    reject_option_like(&base, "a base ref")?;
    clear?;
    fetched(given, cwd, &worktrees?, base, use_default, warnings).await
}

/// Fetches `base` where it's one of `origin`'s branches, and gives its commit, with the hold on the repository's
/// worktrees to make one at it under.
pub(super) async fn fetched(
    given: &Environment,
    cwd: &Path,
    worktrees: &Worktrees,
    mut base: String,
    use_default: bool,
    warnings: &mut Vec<String>,
) -> Result<NewBranch, ApiError> {
    fetch_if_remote(worktrees, &base, warnings).await?;
    let mut changing = worktrees.changing().await?;
    let mut commit = commit_of(given, cwd, &base).await?;
    if use_default && commit.is_none() {
        // An empty clone can outlive the first push from a different checkout, or a lost push reply.
        if super::initial::github_origin(given, cwd).await? {
            drop(changing);
            super::initial::fetch_origin(given, cwd, worktrees).await?;
            changing = worktrees.changing().await?;
            base = default_base(given, cwd).await?;
            reject_option_like(&base, "a base ref")?;
            commit = commit_of(given, cwd, &base).await?;
        }
        if commit.is_none() {
            commit = super::initial::first_commit(given, cwd, &base, &changing).await?;
        }
    }
    let Some(commit) = commit else {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{base} isn't a branch, tag or commit here")));
    };
    Ok(NewBranch { base, commit, changing })
}

/// Takes a worktree git made anyway for made, with a warning.
pub(super) async fn make_on_branch(
    given: &Environment,
    cwd: &Path,
    branch: &BranchName,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<(), ApiError> {
    if !ref_exists(given, cwd, &format!("refs/heads/{branch}")).await? {
        return Err(ApiError::new(ErrorCode::NotFound, format!("there's no branch {branch}")));
    }
    let worktrees = Worktrees::of(given, cwd).await?;
    let changing = worktrees.changing().await?;
    let (was_there, added) = add_worktree(&changing, path, &[&path.to_string_lossy(), branch.as_str()]).await?;
    finish_add(given, cwd, path, branch, was_there, added, warnings).await
}

/// Whether `path` is a finished worktree of the repository at `cwd`, with `branch` checked out.
pub(super) async fn made_there(given: &Environment, cwd: &Path, path: &Path, branch: &BranchName) -> bool {
    if !exists(&path.join(".git")).await {
        return false;
    }
    let dirs = git(given, path, &["rev-parse", "--path-format=absolute", "--git-common-dir", "--git-dir"]);
    let ours = git(given, cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let (Ok(dirs), Ok(ours), Some(head)) = tokio::join!(dirs, ours, branches::checked_out(given, path)) else {
        return false;
    };
    let Some((theirs, record)) =
        dirs.stdout.trim().split_once('\n').filter(|_| dirs.status.success() && ours.status.success())
    else {
        return false;
    };
    theirs == ours.stdout.trim() && head == *branch && !locked_part_made(Path::new(record)).await
}

pub(super) async fn add_worktree(
    changing: &Changing,
    path: &Path,
    args: &[&str],
) -> Result<(bool, GitOutput), ApiError> {
    make_parent(path).await?;
    changing.prune().await?;
    let was_there = exists(path).await;
    let added = changing.add(args).await?;
    Ok((was_there, added))
}

/// Settles what `git worktree add` did: fine, with a warning, if it made the worktree at `path` anyway, as when a
/// `post-checkout` hook fails after the checkout, and an error for why git refused otherwise.
pub(super) async fn finish_add(
    given: &Environment,
    cwd: &Path,
    path: &Path,
    branch: &BranchName,
    was_there: bool,
    added: GitOutput,
    warnings: &mut Vec<String>,
) -> Result<(), ApiError> {
    if added.status.success() {
        return Ok(());
    }
    if !was_there && made_there(given, cwd, path, branch).await {
        warnings.push(format!("git made the worktree, but said: {}", added.stderr));
        return Ok(());
    }
    let code = if added.stderr.contains("already exists") || added.stderr.contains("exists; cannot create") {
        // A path or a branch that wasn't there when this worker looked, made meanwhile by something else.
        ErrorCode::NameTaken
    } else if added.stderr.contains("already") {
        // Git lets a branch be checked out in only one worktree.
        ErrorCode::Conflict
    } else {
        ErrorCode::Worker
    };
    let message = if added.stderr.is_empty() { format!("{} failed", added.command) } else { added.stderr };
    Err(ApiError::new(code, message))
}

async fn make_parent(path: &Path) -> Result<(), ApiError> {
    let Some(parent) = path.parent() else { return Ok(()) };
    let made = off_thread(parent.to_path_buf(), std::fs::create_dir_all).await;
    made.map_err(|e| git_error(format!("creating {}: {e}", parent.display())))
}

pub(super) async fn default_base(given: &Environment, repo: &Path) -> Result<String, ApiError> {
    let head = git(given, repo, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]).await?;
    if head.status.success() && !head.stdout.trim().is_empty() {
        return Ok(head.stdout.trim().to_string());
    }
    let (main, master, current) = tokio::join!(
        ref_exists(given, repo, "origin/main"),
        ref_exists(given, repo, "origin/master"),
        git(given, repo, &["symbolic-ref", "--quiet", "--short", "HEAD"]),
    );
    for (candidate, there) in [("origin/main", main), ("origin/master", master)] {
        if there? {
            return Ok(candidate.to_string());
        }
    }
    let current = current?;
    if current.status.success() {
        return Ok(current.stdout.trim().to_string());
    }
    Ok("HEAD".to_string())
}

/// A failed fetch only warns, since working from the last known commit is better than not working. Holds `worktrees`
/// for reading, since a fetch reads every worktree, before its time limit starts.
async fn fetch_if_remote(worktrees: &Worktrees, base: &str, warnings: &mut Vec<String>) -> Result<(), ApiError> {
    let Some(remote_branch) = base.strip_prefix("origin/") else { return Ok(()) };
    let reading = worktrees.reading().await?;
    match tokio::time::timeout(FETCH_TIMEOUT, reading.fetch(&["--quiet", "origin", remote_branch])).await {
        Ok(Ok(output)) if output.status.success() => {}
        Ok(Ok(output)) => warnings.push(format!("couldn't fetch {base}, using the local copy: {}", output.stderr)),
        Ok(Err(e)) => warnings.push(format!("couldn't fetch {base}, using the local copy: {}", e.message)),
        Err(_) => warnings.push(format!("fetching {base} timed out, using the local copy")),
    }
    Ok(())
}
