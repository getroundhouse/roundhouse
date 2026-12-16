use std::path::Path;
use std::time::Duration;

use process::Environment;
use protocol::client::ApiError;
use protocol::model::{CommitId, RepoUrl};
use protocol::worker::{InitRepository, RepositoryDetails};

use super::{Changing, Worktrees, git, git_error, git_ok};

/// Only refs and HEAD can supply a workspace's base. An orphan branch alone doesn't mean the repository is empty.
async fn empty(given: &Environment, repo: &Path) -> Result<bool, ApiError> {
    Ok(git_ok(given, repo, &["rev-list", "--all", "--max-count=1"]).await?.trim().is_empty())
}

/// Called with the worktree lock held. Use an empty tree even if someone has already staged files.
pub(super) async fn first_commit(
    given: &Environment,
    repo: &Path,
    base: &str,
    _changing: &Changing,
) -> Result<Option<CommitId>, ApiError> {
    if !empty(given, repo).await? {
        return Ok(None);
    }
    let branch = format!("refs/heads/{base}");
    let head = git_ok(given, repo, &["symbolic-ref", "HEAD"]).await?;
    if head.trim() != branch {
        return Ok(None);
    }
    let tree = git_ok(given, repo, &["mktree"]).await?;
    let commit = git_ok(given, repo, &["commit-tree", tree.trim(), "-m", "Initial commit"]).await?;
    let commit = commit.trim();
    if github_origin(given, repo).await? {
        // Publish first. If GitHub refuses, a retry must still see an empty repository.
        tokio::time::timeout(PUBLISH_WITHIN, publish(given, repo, &branch, commit))
            .await
            .map_err(|_| git_error("Publishing the first commit to GitHub timed out."))??;
    }
    // An empty expected value means the branch must still be unborn.
    git_ok(given, repo, &["update-ref", &branch, commit, ""]).await?;
    Ok(Some(CommitId::from(commit)))
}

pub(super) async fn github_origin(given: &Environment, repo: &Path) -> Result<bool, ApiError> {
    let origin = git(given, repo, &["config", "--get", "remote.origin.url"]).await?;
    match origin.status.code() {
        Some(0) => Ok(RepoUrl::without_credential(origin.stdout.trim()).and_then(|url| url.on_github()).is_some()),
        Some(1) => Ok(false),
        _ => Err(git_error("Couldn't read the repository's origin.")),
    }
}

/// A hung credential helper mustn't hold the worktree lock indefinitely.
const PUBLISH_WITHIN: Duration = Duration::from_secs(30);

async fn publish(given: &Environment, repo: &Path, branch: &str, commit: &str) -> Result<(), ApiError> {
    // A push URL can point somewhere else, even at several repositories. Only publish to the one we checked.
    let fetch = git(given, repo, &["remote", "get-url", "origin"]).await?;
    let push = git(given, repo, &["remote", "get-url", "--push", "--all", "origin"]).await?;
    if !fetch.status.success()
        || !push.status.success()
        || fetch.stdout != push.stdout
        || push.stdout.lines().count() != 1
    {
        return Err(git_error("The repository needs a single matching fetch and push address for its first commit."));
    }
    let listed = git(given, repo, &["ls-remote", "--refs", "origin"]).await?;
    if !listed.status.success() {
        return Err(git_error("Couldn't check whether the repository on GitHub is empty."));
    }
    if !listed.stdout.is_empty() {
        return Err(git_error("The repository on GitHub already has history. Fetch it before making a workspace."));
    }
    let sent = git(
        given,
        repo,
        &["push", "--no-follow-tags", "--no-recurse-submodules", "origin", &format!("{commit}:{branch}")],
    )
    .await?;
    if !sent.status.success() {
        return Err(git_error("Couldn't push the first commit to GitHub. Check the repository's write access."));
    }
    Ok(())
}

pub(crate) async fn inspect_repository(machine: &Environment, path: &str) -> Result<RepositoryDetails, ApiError> {
    let repo = Path::new(path);
    // Only inspect this checkout and shared refs. Another worktree's HEAD may still be under construction.
    let history = git_ok(machine, repo, &["rev-list", "--single-worktree", "--all", "--max-count=1"]);
    let (address, history) = tokio::try_join!(super::repo_url(machine, repo), history)?;
    Ok(RepositoryDetails { url: address.url, empty: history.trim().is_empty() })
}

/// Build beside the destination so a failure leaves no partial repository. For an existing folder only
/// the finished .git directory moves, leaving even ignored and hidden files untouched.
pub(crate) async fn init_repository(given: &Environment, asked: InitRepository) -> Result<(), ApiError> {
    let path = Path::new(&asked.path);
    let parent =
        path.parent().filter(|_| path.is_absolute()).ok_or_else(|| git_error("Choose a repository folder."))?;
    let staging = if asked.existing { path } else { parent };
    let temp =
        super::off_thread(staging.to_owned(), |dir| tempfile::Builder::new().prefix(".roundhouse-").tempdir_in(dir))
            .await
            .map_err(|e| git_error(format!("Couldn't prepare a repository in {}: {e}", staging.display())))?;
    let prepared = temp.path().join("repository");
    git_ok(given, temp.path(), &["init", "--quiet", "repository"]).await?;
    if asked.existing {
        super::clones::rename(&prepared.join(".git"), &path.join(".git")).await
    } else {
        super::clones::rename(&prepared, path).await
    }
}

pub(crate) async fn link_repository(
    given: &Environment,
    asked: protocol::worker::LinkRepository,
) -> Result<(), ApiError> {
    let path = Path::new(&asked.path);
    let Some(name) = asked.url.on_github() else { return Err(git_error("Choose a GitHub repository.")) };
    // A retry after a failed fetch can find the remote already added. Never replace an unrelated remote.
    let current = git(given, path, &["config", "--get", "remote.origin.url"]).await?;
    match current.status.code() {
        Some(1) => {
            git_ok(given, path, &["remote", "add", "origin", asked.url.as_str()]).await?;
        }
        Some(0)
            if RepoUrl::without_credential(current.stdout.trim()).and_then(|url| url.on_github()).as_ref()
                == Some(&name) => {}
        _ => return Err(git_error("This folder already has a different origin.")),
    }
    // Fetch remote branches for the next workspace. Leave HEAD, the index and all files in the folder alone.
    fetch_origin(given, path, &Worktrees::of(given, path).await?).await
}

pub(super) async fn fetch_origin(given: &Environment, path: &Path, worktrees: &Worktrees) -> Result<(), ApiError> {
    let reading = worktrees.reading().await?;
    let fetched = reading.fetch(&["--no-tags", "--no-recurse-submodules", "origin"]);
    let fetch = tokio::time::timeout(super::making::FETCH_TIMEOUT, fetched)
        .await
        .map_err(|_| git_error("Fetching the linked repository timed out."))??;
    drop(reading);
    if !fetch.status.success() {
        return Err(git_error("Couldn't fetch the linked repository. Check access to GitHub and try again."));
    }
    // Empty repositories have no remote HEAD until their first workspace.
    let set_head = git(given, path, &["remote", "set-head", "origin", "--auto"]);
    tokio::time::timeout(super::making::FETCH_TIMEOUT, set_head)
        .await
        .map_err(|_| git_error("Looking up the default branch timed out."))??;
    Ok(())
}
