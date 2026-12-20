use std::path::Path;

use process::Environment;
use protocol::client::ApiError;
use protocol::model::{ChangeStatus, CommitId};

use super::super::changes::{tracked, untracked};
use super::super::git;

/// `git diff --no-index` reads this as no file on every platform.
pub(super) const NOTHING: &str = "/dev/null";

pub(super) struct Entry {
    pub(super) found: Found,
    /// A deletion has no version, even where the worktree still holds the file, untracked.
    pub(super) deleted: bool,
}

pub(super) enum Found {
    Patch(Patch),
    /// A change git counts no lines of: binary, or larger than git compares.
    Binary,
    /// No change: the file is as the base has it, or it's in neither, or git ignores it.
    Unchanged,
}

pub(super) enum Patch {
    /// A rename's old path then its new one, or only the file's path.
    Tracked(Vec<String>),
    Untracked(String),
}

/// Falls back to the untracked entry where git tracks no change at `file`, as a request from before `untracked` names
/// either. Where git no longer finds the rename from `from`, it's only `file`.
pub(super) async fn found(
    given: &Environment,
    worktree: &Path,
    base: &CommitId,
    (file, untracked): (&str, bool),
    from: Option<&str>,
) -> Result<Entry, ApiError> {
    if !untracked && let Some(entry) = found_tracked(given, worktree, base, file, from).await? {
        return Ok(entry);
    }
    Ok(Entry { found: found_untracked(given, worktree, file).await?, deleted: false })
}

async fn found_tracked(
    given: &Environment,
    worktree: &Path,
    base: &CommitId,
    file: &str,
    from: Option<&str>,
) -> Result<Option<Entry>, ApiError> {
    let paths: Vec<&str> = from.into_iter().chain([file]).collect();
    let tracked = tracked(given, worktree, base, &paths).await?;
    let Some(listed) = tracked.into_iter().find(|listed| listed.path == file.as_bytes()) else { return Ok(None) };
    let deleted = listed.status == ChangeStatus::Deleted;
    if listed.lines.is_none() {
        return Ok(Some(Entry { found: Found::Binary, deleted }));
    }
    let renamed = listed.status == ChangeStatus::Renamed && listed.from.as_deref() == from.map(str::as_bytes);
    let paths = if renamed { paths } else { vec![file] };
    let found = Found::Patch(Patch::Tracked(paths.into_iter().map(str::to_string).collect()));
    Ok(Some(Entry { found, deleted }))
}

async fn found_untracked(given: &Environment, worktree: &Path, file: &str) -> Result<Found, ApiError> {
    let untracked = untracked(given, worktree, &[file]).await?;
    if !untracked.iter().any(|listed| listed.path == file.as_bytes()) {
        return Ok(Found::Unchanged);
    }
    // git counts an untracked file's lines only against nothing.
    let args = ["diff", "--no-index", "--numstat", "--no-ext-diff", "--no-textconv", "--", NOTHING, file];
    let counted = git(given, worktree, &args).await?.compared()?;
    if counted.starts_with("-\t-\t") {
        return Ok(Found::Binary);
    }
    Ok(Found::Patch(Patch::Untracked(file.to_string())))
}
