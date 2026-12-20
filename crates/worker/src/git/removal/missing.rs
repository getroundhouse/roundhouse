//! Recovering a missing checkout or an empty folder git has already forgotten.
//! Permission errors and an unreadable repository still fail the archive.

use std::fs;
use std::io;
use std::path::Path;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::GitStatus;

use super::super::{Worktrees, git_error, off_thread, status};
use super::deleting::{Deleting, couldnt_lock};
use crate::deleting::Deleter;

enum Folder {
    Gone,
    Empty { checkout_present: bool },
    Files,
}

/// The archive's first check, before stopping anything. Only a folder with nothing to lose gets an empty status.
pub async fn archive_status(given: &Environment, checkout: &Path, path: &str) -> Result<GitStatus, ApiError> {
    match inspect(given, checkout, Path::new(path)).await? {
        None => status(given, path).await,
        Some(Folder::Gone | Folder::Empty { .. }) => Ok(GitStatus::default()),
        Some(Folder::Files) => Err(warning(checkout)),
    }
}

fn warning(checkout: &Path) -> ApiError {
    ApiError::new(
        ErrorCode::NeedsForce,
        format!(
            "The project checkout is missing at {}. Reconnect the project if it moved. Archiving anyway deletes the \
             remaining files. Both committed and uncommitted work may be unrecoverable.",
            checkout.display()
        ),
    )
}

/// Checks again after agents have stopped. Removing an empty directory fails if anything arrived since the check.
pub(super) async fn remove_if_missing(
    given: &Environment,
    checkout: &Path,
    worktree: &Path,
    force: bool,
    deleting: &Path,
    deleter: &Deleter,
) -> Result<bool, ApiError> {
    match inspect(given, checkout, worktree).await? {
        None => return Ok(false),
        Some(Folder::Gone) => {}
        Some(Folder::Empty { .. }) => {
            off_thread(worktree.to_owned(), fs::remove_dir)
                .await
                .map_err(|e| git_error(format!("couldn't remove the empty folder {}: {e}", worktree.display())))?;
        }
        Some(Folder::Files) if !force => return Err(warning(checkout)),
        Some(Folder::Files) => {
            let held = Deleting::lock(deleting).await.map_err(|e| couldnt_lock(deleting, &e))?;
            held.move_in(worktree).await?;
            held.delete_waiting(given, deleter).await;
        }
    }
    Ok(true)
}

/// None when the ordinary git checks apply.
async fn inspect(given: &Environment, checkout: &Path, worktree: &Path) -> Result<Option<Folder>, ApiError> {
    let repo = checkout.to_owned();
    let found = off_thread(worktree.to_owned(), move |folder| {
        let checkout_present = repo.try_exists()?;
        if checkout_present && folder.join(".git").try_exists()? {
            return Ok(None);
        }
        let meta = match folder.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((!checkout_present).then_some(Folder::Gone)),
            Err(e) => return Err(e),
        };
        if !meta.is_dir() || meta.is_symlink() {
            return Err(io::Error::other("expected a workspace directory"));
        }
        if fs::read_dir(&folder)?.next().transpose()?.is_none() {
            return Ok(Some(Folder::Empty { checkout_present }));
        }
        if checkout_present {
            return Ok(None);
        }
        // A folder left without its .git file can be removed with force. A different checkout cannot.
        let dot_git = folder.join(".git");
        match dot_git.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(file) if file.is_file() && points_back(&fs::read_to_string(dot_git)?, &folder, &repo) => {}
            Ok(_) => return Err(io::Error::other("the folder doesn't belong to this checkout")),
        }
        Ok(Some(Folder::Files))
    })
    .await
    .map_err(|e| git_error(format!("couldn't check {} for archiving: {e}", worktree.display())))?;
    // They may have reconnected first. Only claim an empty folder if Git has no worktree left there.
    if let Some(Folder::Empty { checkout_present: true }) = found {
        let held = Worktrees::of(given, checkout).await?.changing().await?;
        let folder =
            off_thread(worktree.to_owned(), |p| p.canonicalize()).await.map_err(|e| git_error(e.to_string()))?;
        if held.linked_paths().await?.contains(&folder) {
            return Ok(None);
        }
    }
    Ok(found)
}

fn points_back(text: &str, folder: &Path, repo: &Path) -> bool {
    let Some(named) = text.trim_end().strip_prefix("gitdir: ") else { return false };
    // Git writes ordinary paths on Windows, while the hub stores the verbatim path from canonicalize.
    let checkout = repo.to_string_lossy();
    let path = checkout.strip_prefix(r"\\?\").unwrap_or(&checkout);
    folder.join(named).parent() == Some(Path::new(path).join(".git/worktrees").as_path())
}
