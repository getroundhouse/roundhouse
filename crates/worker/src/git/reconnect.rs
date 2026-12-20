//! Reconnecting a moved checkout. A fresh clone may have the same origin but lacks the private branches
//! and worktree records that the original checkout held.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::RepairCheckout;

use super::{Worktrees, git_error, off_thread, repo_url};

/// Check the origin and each surviving workspace link before git rewrites any of them.
pub async fn repair_checkout(machine: &Environment, asked: &RepairCheckout) -> Result<(), ApiError> {
    let repo = Path::new(&asked.path);
    let found = repo_url(machine, repo).await?;
    if asked.url.is_some() && asked.url != found.url {
        return Err(ApiError::new(ErrorCode::Conflict, "the selected checkout has a different origin"));
    }
    let held = Worktrees::of(machine, repo).await?.changing().await?;
    let listed = held.linked_paths().await?;
    let worktrees = asked.worktrees.clone();
    let missing = off_thread(repo.to_owned(), move |_| missing_link(&listed, worktrees))
        .await
        .map_err(|e| git_error(format!("couldn't check the workspace links: {e}")))?;
    if let Some(path) = missing {
        return Err(ApiError::new(
            ErrorCode::Conflict,
            format!("the selected checkout has no record of {path}. Choose the original checkout that moved"),
        ));
    }
    held.repair().await
}

fn missing_link(links: &HashSet<PathBuf>, worktrees: Vec<String>) -> std::io::Result<Option<String>> {
    for path in worktrees {
        let folder = Path::new(&path);
        if folder.join(".git").try_exists()? && !links.contains(&folder.canonicalize()?) {
            return Ok(Some(path));
        }
    }
    Ok(None)
}
