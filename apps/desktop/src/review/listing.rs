use std::sync::Arc;

use gpui_kit::{Context, SharedString};
use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, LineCounts, Observed, WorkspaceId};

use super::Review;
use super::listed::Summary;
use crate::patch::FileStatus;
use client_core::workspace_lines::counted;

/// One path can be two changed files, as a file taken out of git's index and left in the worktree is: its deletion and
/// the untracked file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChangedEntry {
    pub path: SharedString,
    pub untracked: bool,
}

impl ChangedEntry {
    /// `shared` says whether another file of the list is at that path. A patch says which of its files git tracks only
    /// where a path is twice.
    pub fn is(&self, path: &str, untracked: bool, shared: bool) -> bool {
        self.path.as_ref() == path && (!shared || self.untracked == untracked)
    }

    pub(super) fn in_summary<'a>(&self, summary: &'a ChangeSummary) -> Option<&'a ChangedFile> {
        let shared = summary.files.iter().filter(|file| file.path == self.path.as_ref()).count() > 1;
        summary.files.iter().find(|file| self.is(&file.path, file.at().untracked, shared))
    }

    pub(super) fn at(&self) -> ChangedFileAt {
        ChangedFileAt { untracked: self.untracked, path: self.path.to_string() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangedRow {
    pub path: SharedString,
    pub untracked: bool,
    pub status: FileStatus,
    pub added: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub rows: Arc<[ChangedRow]>,
    /// Past those in `rows`, which the summary leaves out.
    pub left_out: u64,
}

impl ChangedRow {
    pub fn entry(&self) -> ChangedEntry {
        ChangedEntry { path: self.path.clone(), untracked: self.untracked }
    }
}

impl Listing {
    pub fn changed(&self) -> usize {
        self.rows.len().saturating_add(counted(self.left_out))
    }
}

impl Review {
    /// `None` until the workspace's level has listed them. The file the file tab shows is read again where the summary
    /// moves it.
    pub fn take_summary(&mut self, changes: Option<&Observed<ChangeSummary>>, cx: &mut Context<Self>) {
        let Some(changes) = changes else { return };
        let summarized = match changes {
            Observed::Current { value } | Observed::AsOf { value, .. } => Some(value.clone()),
            Observed::NotKnown | Observed::Unknown => None,
        };
        let file = self.listed.take().and_then(|listed| listed.file);
        self.listed = Some(Summary { summarized, file });
        self.list_again(cx);
        self.say_what_changes(cx);
        self.read_the_file_again_if_it_moved(cx);
    }

    pub fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub fn listing(&self) -> Option<&Listing> {
        self.listing.as_ref()
    }

    pub fn totals(&self) -> (usize, usize) {
        let summarized = self.listed.as_ref().and_then(|listed| listed.summarized.as_ref());
        summarized.map_or((0, 0), |summarized| (counted(summarized.lines.added), counted(summarized.lines.removed)))
    }

    fn list_again(&mut self, cx: &mut Context<Self>) {
        self.listing = self.listed.as_ref().map(|listed| match &listed.summarized {
            Some(summarized) => Listing {
                rows: by_path(summarized.files.iter().map(summarized_row).collect()),
                left_out: summarized.left_out,
            },
            None => Listing::default(),
        });
        cx.notify();
    }
}

/// One that isn't tracked as added, and one that changed between a file, a link and a submodule as modified.
pub(super) fn file_status(status: ChangeStatus) -> FileStatus {
    match status {
        ChangeStatus::Added | ChangeStatus::Untracked => FileStatus::Added,
        ChangeStatus::Deleted => FileStatus::Removed,
        ChangeStatus::Renamed => FileStatus::Renamed,
        ChangeStatus::Modified | ChangeStatus::TypeChanged | ChangeStatus::Unknown => FileStatus::Modified,
    }
}

fn by_path(mut rows: Vec<ChangedRow>) -> Arc<[ChangedRow]> {
    rows.sort_by(|a, b| (&a.path, a.untracked).cmp(&(&b.path, b.untracked)));
    rows.into()
}

fn summarized_row(file: &ChangedFile) -> ChangedRow {
    let status = file_status(file.status);
    let count = |lines: fn(LineCounts) -> u64| file.lines.map_or(0, |counts| counted(lines(counts)));
    ChangedRow {
        path: file.path.clone().into(),
        untracked: file.at().untracked,
        status,
        added: count(|counts| counts.added),
        removed: count(|counts| counts.removed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[spec_link::spec(
        "diff/changes.md",
        "changes-lists-every-file-the-workspace-changes-with-how-many-lines-each-adds-and-removes"
    )]
    #[test]
    fn a_summarized_file_lists_with_the_status_a_patch_would_give_it() {
        let file = |status| ChangedFile {
            path: "a.rs".into(),
            from: None,
            status,
            lines: Some(LineCounts { added: 2, removed: 1 }),
            version: None,
            name_not_utf8: false,
        };
        let cases = [
            (ChangeStatus::Added, FileStatus::Added),
            (ChangeStatus::Untracked, FileStatus::Added),
            (ChangeStatus::Modified, FileStatus::Modified),
            (ChangeStatus::TypeChanged, FileStatus::Modified),
            (ChangeStatus::Deleted, FileStatus::Removed),
            (ChangeStatus::Renamed, FileStatus::Renamed),
            (ChangeStatus::Unknown, FileStatus::Modified),
        ];

        for (status, listed) in cases {
            let row = summarized_row(&file(status));
            assert_eq!((row.status, row.added, row.removed), (listed, 2, 1), "{status:?}");
        }
    }
}
