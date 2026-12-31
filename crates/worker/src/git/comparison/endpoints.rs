use std::path::Path;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::DiffRange;
use protocol::model::CommitId;

use crate::git::{Worktrees, bases, commit_of, git, git_error, reject_option_like, repo_url};

pub(super) async fn merge_base(
    given: &Environment,
    worktree: &Path,
    range: &DiffRange,
    fetch: &[CommitId],
) -> Result<CommitId, ApiError> {
    let exact = full_id(&range.base);
    let base = if exact {
        CommitId::from(range.base.to_ascii_lowercase())
    } else {
        resolve(given, worktree, &range.base).await?
    };
    ensure(given, worktree, exact.then_some(&base), range.tip.as_ref(), fetch).await?;
    let tip = range.tip.as_ref().map_or("HEAD", CommitId::as_str);
    let found = git(given, worktree, &["merge-base", base.as_str(), tip]).await?;
    if found.status.code() == Some(1) {
        return Err(git_error(format!("{} and {tip} have no common ancestor.", range.base)));
    }
    Ok(CommitId::from(found.succeeded()?.trim()))
}

async fn resolve(given: &Environment, worktree: &Path, name: &str) -> Result<CommitId, ApiError> {
    if let Some(id) = bases::commit(given, worktree, name).await? {
        return Ok(id);
    }
    reject_option_like(name, "a comparison base")?;
    let missing = || ApiError::new(ErrorCode::NotFound, format!("Couldn't find a commit for {name}."));
    if name == "HEAD" {
        return commit_of(given, worktree, name).await?.ok_or_else(missing);
    }
    // Reject revision expressions, including the previous checkout syntax accepted by --branch.
    let check = ["check-ref-format", "--allow-onelevel", name];
    if name.contains('\0') || !git(given, worktree, &check).await?.status.success() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "Choose a branch, tag or commit."));
    }
    let args = ["rev-parse", "--verify", "--quiet", "--symbolic-full-name", "--end-of-options", name];
    let found = git(given, worktree, &args).await?;
    let reference = found.stdout.trim_end_matches(['\r', '\n']);
    let matches = ["refs/heads/", "refs/remotes/", "refs/tags/"].iter().any(|prefix| {
        reference
            .strip_prefix(prefix)
            .is_some_and(|short| if name.starts_with("refs/") { reference == name } else { short == name })
    });
    if !found.status.success() || !matches {
        return Err(missing());
    }
    commit_of(given, worktree, reference).await?.ok_or_else(missing)
}

fn full_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Only the hub can authorize fetching a missing endpoint of a pull request comparison.
pub(super) async fn ensure(
    given: &Environment,
    worktree: &Path,
    base: Option<&CommitId>,
    tip: Option<&CommitId>,
    fetch: &[CommitId],
) -> Result<(), ApiError> {
    let mut missing = Vec::new();
    for id in base.into_iter().chain(tip) {
        if !full_id(id.as_str()) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{id} isn't a commit's full object ID.")));
        }
        if commit_of(given, worktree, id.as_str()).await?.as_ref() == Some(id) {
            continue;
        }
        if !fetch.contains(id) {
            return Err(absent(id));
        }
        missing.push(id);
    }
    if missing.is_empty() {
        return Ok(());
    }

    // Without the remote, git fetch can read a folder named origin in the worktree.
    if repo_url(given, worktree).await?.url.is_none() {
        return Err(ApiError::new(ErrorCode::NotFound, "There's no origin remote to fetch the missing commits from."));
    }
    // Leave FETCH_HEAD, tags and remote-tracking refs alone even when origin has a custom fetch refspec.
    let mut args = vec![
        "--quiet",
        "--no-auto-maintenance",
        "--no-write-fetch-head",
        "--no-recurse-submodules",
        "--no-prune",
        "--no-tags",
        "--refmap=",
        "origin",
    ];
    args.extend(missing.iter().map(|id| id.as_str()));
    let reading = Worktrees::of(given, worktree).await?.reading().await?;
    if !reading.fetch(&args).await?.status.success() {
        // Git's error can include credentials from the remote URL.
        return Err(git_error("Couldn't fetch the missing commits from origin."));
    }
    for id in missing {
        if commit_of(given, worktree, id.as_str()).await?.as_ref() != Some(id) {
            return Err(absent(id));
        }
    }
    Ok(())
}

fn absent(id: &CommitId) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("Commit {id} isn't available here."))
}
