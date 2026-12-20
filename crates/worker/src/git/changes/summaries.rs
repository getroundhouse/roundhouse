use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, ChangedFilesPage, CommitId, LineCounts, MOST_FILES_LISTED,
};

use super::listing::{Listed, listed};
use super::seen::Seen;

/// Shared by every clone, so whatever summarizes a worktree or pages through its files reads only those changed since.
#[derive(Clone)]
pub(crate) struct ChangeSummaries {
    seen: Arc<Mutex<HashMap<PathBuf, Seen>>>,
    /// The most files a summary or a page lists: [`MOST_FILES_LISTED`], but in tests that page through fewer.
    most_listed: usize,
}

impl Default for ChangeSummaries {
    fn default() -> Self {
        Self { seen: Arc::default(), most_listed: MOST_FILES_LISTED }
    }
}

impl ChangeSummaries {
    #[cfg(test)]
    pub(super) fn listing_at_most(most: usize) -> Self {
        Self { most_listed: most, ..Self::default() }
    }

    /// Summarizes the changes as [`ChangeSummary`] says. It keeps what it read of every changed file, including those
    /// the summary leaves out, whose lines its totals count.
    pub(crate) async fn summarize(
        &self,
        given: &Environment,
        worktree: &Path,
        base_ref: Option<&str>,
    ) -> Result<ChangeSummary, ApiError> {
        let (base, files) = self.changed(given, worktree, base_ref).await?;
        Ok(ChangeSummary::listing_at_most(base, files, self.most_listed))
    }

    /// Lists the changed files after `after`, as [`ChangedFilesPage`] says. It reads every changed file, as a summary
    /// does, since the page's order puts untracked files last and git lists neither kind in it.
    pub(crate) async fn page_after(
        &self,
        given: &Environment,
        worktree: &Path,
        base_ref: Option<&str>,
        after: &ChangedFileAt,
    ) -> Result<ChangedFilesPage, ApiError> {
        let (base, files) = self.changed(given, worktree, base_ref).await?;
        Ok(ChangedFilesPage::after(base, files, after, self.most_listed))
    }

    pub(crate) async fn page_at_occurrence(
        &self,
        given: &Environment,
        worktree: &Path,
        base_ref: Option<&str>,
        after: &ChangedFileAt,
        occurrence: usize,
    ) -> Result<ChangedFilesPage, ApiError> {
        let (base, files) = self.changed(given, worktree, base_ref).await?;
        Ok(ChangedFilesPage::after_occurrence(base, files, after, occurrence, self.most_listed))
    }

    pub(crate) fn forget(&self, worktree: &Path) {
        self.seen.lock().remove(worktree);
    }

    #[cfg(test)]
    pub(crate) fn keeps(&self, worktree: &Path) -> bool {
        self.seen.lock().contains_key(worktree)
    }

    async fn changed(
        &self,
        given: &Environment,
        worktree: &Path,
        base_ref: Option<&str>,
    ) -> Result<(CommitId, Vec<ChangedFile>), ApiError> {
        let (base, files) = listed(given, worktree, base_ref).await?;
        // Taken out while the files are read, so the lock isn't held over reading them. Another summary of the
        // worktree meanwhile reads each of its files again, and whichever finishes last is kept.
        let before = self.seen.lock().remove(worktree).unwrap_or_default();
        let at = worktree.to_path_buf();
        let (files, seen) = tokio::task::spawn_blocking(move || versioned(&at, files, &before)).await.map_err(|e| {
            ApiError::new(ErrorCode::Internal, format!("reading a worktree's changed files stopped: {e}"))
        })?;
        self.seen.lock().insert(worktree.to_path_buf(), seen);
        Ok((base, files))
    }
}

fn versioned(worktree: &Path, files: Vec<Listed>, before: &Seen) -> (Vec<ChangedFile>, Seen) {
    let at = SystemTime::now();
    let mut seen = Seen::default();
    let changed = files
        .into_iter()
        .map(|file| {
            // One deleted from the index can be in the worktree still, untracked, as another entry here.
            let deleted = file.status == ChangeStatus::Deleted;
            let read = (!deleted).then(|| before.look(&mut seen, worktree, &file.path, at)).flatten();
            let lines = if file.status == ChangeStatus::Untracked {
                read.as_ref().and_then(|read| read.lines).map(new_lines)
            } else {
                file.lines
            };
            let name_not_utf8 = !is_utf8(&file.path) || file.from.as_deref().is_some_and(|from| !is_utf8(from));
            ChangedFile {
                path: lossy(file.path),
                from: file.from.map(lossy),
                status: file.status,
                lines,
                version: read.map(|read| read.version),
                name_not_utf8,
            }
        })
        .collect();
    (changed, seen)
}

fn new_lines(added: u64) -> LineCounts {
    LineCounts { added, removed: 0 }
}

/// Spells a path that isn't UTF-8 as a [`protocol::model::GitDiff`]'s patch has it, which
/// [`ChangedFile::name_not_utf8`] marks.
fn lossy(path: Vec<u8>) -> String {
    String::from_utf8_lossy_owned(path)
}

fn is_utf8(path: &[u8]) -> bool {
    std::str::from_utf8(path).is_ok()
}
