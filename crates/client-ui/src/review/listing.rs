use std::sync::Arc;

use client_core::workspace_lines::counted;
use gpui_kit::{Context, SharedString};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileVersion, LineCounts, Observed, WorkspaceId,
};

use super::Review;
use crate::patch::FileStatus;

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

    pub fn in_summary<'a>(&self, summary: &'a ChangeSummary) -> Option<&'a ChangedFile> {
        let shared = listed_at(summary, &self.path).count() > 1;
        listed_at(summary, &self.path).find(|file| self.is(&file.path, file.at().untracked, shared))
    }

    pub(super) fn at(&self) -> ChangedFileAt {
        ChangedFileAt { untracked: self.untracked, path: self.path.to_string() }
    }
}

/// What a summary says the worktree holds at a path. It changes whenever the file there does, as far as the summary can
/// tell, and not as git's index takes the file, which changes only its diff. A listed file's doesn't change as the base
/// moves, and an unlisted one's does, since that's what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// Listed nowhere: as this base has it, ignored by git, or past the most a summary lists.
    Unlisted(CommitId),
    /// Deleted, or renamed to another path.
    Gone,
    /// Changed or new, at a version that's `None` where the worker couldn't read it.
    Changed(Option<FileVersion>),
}

impl Held {
    /// Where the path is listed twice, as a deletion from git's index and the untracked file left in the worktree, the
    /// untracked file is what's there.
    pub fn at(summary: &ChangeSummary, path: &str) -> Held {
        let there = listed_at(summary, path).find(|file| file.status != ChangeStatus::Deleted);
        if let Some(file) = there {
            return Held::Changed(file.version.clone());
        }
        let moved_away = summary.files.iter().any(|file| file.from.as_deref() == Some(path));
        if moved_away || listed_at(summary, path).next().is_some() {
            Held::Gone
        } else {
            Held::Unlisted(summary.base_commit.clone())
        }
    }
}

fn listed_at<'a>(summary: &'a ChangeSummary, path: &str) -> impl Iterator<Item = &'a ChangedFile> {
    summary.files.iter().filter(move |file| file.path == path)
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

    pub fn row(&self, entry: &ChangedEntry) -> Option<&ChangedRow> {
        let shared = self.rows.iter().filter(|row| row.path == entry.path).count() > 1;
        self.rows.iter().find(|row| entry.is(&row.path, row.untracked, shared))
    }
}

impl Review {
    pub fn take_summary(&mut self, changes: Option<&Observed<ChangeSummary>>, cx: &mut Context<Self>) {
        let Some(changes) = changes else { return };
        let fresh = self.watched.as_ref() != Some(changes);
        if fresh {
            self.watched = Some(changes.clone());
        }
        match self.comparison() {
            None => self.list_again(cx),
            Some(range) if fresh && range.tip.is_none() => self.read_comparison(cx),
            Some(_) => {}
        }
    }

    pub(super) fn summary(&self) -> Option<&ChangeSummary> {
        if self.comparison.is_some() {
            return Some(&self.compared()?.summary);
        }
        match self.watched.as_ref()? {
            Observed::Current { value } | Observed::AsOf { value, .. } => Some(value),
            Observed::NotKnown | Observed::Unknown => None,
        }
    }

    pub fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub fn listing(&self) -> Option<&Listing> {
        self.listing.as_ref()
    }

    pub fn totals(&self) -> (usize, usize) {
        self.summary().map_or((0, 0), |summary| (counted(summary.lines.added), counted(summary.lines.removed)))
    }

    pub(super) fn list_again(&mut self, cx: &mut Context<Self>) {
        self.listing = match self.summary() {
            Some(summary) => Some(Listing {
                rows: by_path(summary.files.iter().map(summarized_row).collect()),
                left_out: summary.left_out,
            }),
            None if self.comparison.is_none() && self.watched.is_some() => Some(Listing::default()),
            None => None,
        };
        self.say_what_changes(cx);
        self.read_the_file_again_if_it_moved(cx);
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

    #[test]
    fn what_s_held_at_a_path_is_the_version_of_the_file_there_and_not_its_status() {
        let file = |path: &str, from: Option<&str>, status, version: Option<&str>| ChangedFile {
            path: path.into(),
            from: from.map(Into::into),
            status,
            lines: None,
            version: version.map(|version| FileVersion::from(version.to_string())),
            name_not_utf8: false,
        };
        let changed = |version: &str| Held::Changed(Some(FileVersion::from(version.to_string())));
        let cases = [
            (vec![], Held::Unlisted(CommitId::from("0000000"))),
            (vec![file("b.rs", None, ChangeStatus::Modified, Some("1"))], Held::Unlisted(CommitId::from("0000000"))),
            (vec![file("a.rs", None, ChangeStatus::Modified, Some("1"))], changed("1")),
            (vec![file("a.rs", None, ChangeStatus::Added, Some("1"))], changed("1")),
            (vec![file("a.rs", None, ChangeStatus::Untracked, Some("1"))], changed("1")),
            (vec![file("a.rs", Some("z.rs"), ChangeStatus::Renamed, Some("1"))], changed("1")),
            (vec![file("a.rs", None, ChangeStatus::Modified, None)], Held::Changed(None)),
            (vec![file("a.rs", None, ChangeStatus::Deleted, None)], Held::Gone),
            (vec![file("b.rs", Some("a.rs"), ChangeStatus::Renamed, Some("1"))], Held::Gone),
            (
                vec![
                    file("a.rs", None, ChangeStatus::Deleted, None),
                    file("a.rs", None, ChangeStatus::Untracked, Some("2")),
                ],
                changed("2"),
            ),
        ];

        for (files, held) in cases {
            let summary = ChangeSummary::new(CommitId::from("0000000"), files.clone());
            assert_eq!(Held::at(&summary, "a.rs"), held, "{files:?}");
        }
    }
}
