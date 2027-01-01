use serde::{Deserialize, Serialize};

use super::{ChangedFile, ChangedFileAt, LineCounts};
use crate::model::CommitId;

/// Committed, uncommitted and untracked changes, but no file git ignores. A worker sends it to its hub, and the hub to
/// clients as [`Observation::WorkspaceChanges`](crate::model::Observation::WorkspaceChanges), in the same form.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangeSummary {
    /// The starting commit of this comparison. The workspace uses the recorded review's merge base when it can,
    /// otherwise the merge base with its base ref or HEAD. A file's lines can change with this alone.
    #[n(1)]
    pub base_commit: CommitId,
    /// Including the files `files` leaves out.
    #[n(2)]
    pub lines: LineCounts,
    /// At most [`MOST_FILES_LISTED`], tracked ones first, so an unignored folder of 300,000 files doesn't crowd out
    /// the agent's ten edits.
    #[n(3)]
    pub files: Vec<ChangedFile>,
    /// A client says how many there are, and reads none of them. 0 from a worker from before the bound.
    #[serde(default, skip_serializing_if = "crate::skipped::is_zero")]
    #[n(4)]
    pub left_out: u64,
}

/// The most files a [`ChangeSummary`] lists. At about 150 bytes a file in JSON, the most a summary sends is about
/// 750 KB, which every client that follows its workspace is sent whole on each change.
pub const MOST_FILES_LISTED: usize = 5_000;

impl ChangeSummary {
    pub fn new(base_commit: CommitId, files: Vec<ChangedFile>) -> Self {
        Self::listing_at_most(base_commit, files, MOST_FILES_LISTED)
    }

    pub fn listing_at_most(base_commit: CommitId, files: Vec<ChangedFile>, most: usize) -> Self {
        let lines = files.iter().filter_map(|file| file.lines).fold(LineCounts::default(), LineCounts::plus);
        let (files, left_out) = first_in_order(files, most);
        Self { base_commit, lines, files, left_out }
    }
}

/// Read from the worktree as it is when it's asked for, so it can be newer than the summary it follows.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangedFilesPage {
    /// A page against another base than the summary's is of the worktree after the base moved, so doesn't follow it.
    #[n(1)]
    pub base_commit: CommitId,
    /// At most [`MOST_FILES_LISTED`], after the file the page was asked to follow.
    #[n(2)]
    pub files: Vec<ChangedFile>,
    /// 0 on the last page.
    #[n(3)]
    pub left_out: u64,
}

impl ChangedFilesPage {
    /// The file `after` names needn't be in `files`: the page starts at the first file after where it would be. Names
    /// that aren't UTF-8 can read the same, so of the files named as `after` is, it starts after the `occurrence`th,
    /// from 1.
    pub fn after(
        base_commit: CommitId,
        mut files: Vec<ChangedFile>,
        after: &ChangedFileAt,
        mut occurrence: usize,
        most: usize,
    ) -> Self {
        // A stable sort keeps them in the order they came.
        files.retain(|file| match file.order().cmp(&(after.untracked, after.path.as_str())) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal if occurrence > 0 => {
                occurrence -= 1;
                false
            }
            std::cmp::Ordering::Equal | std::cmp::Ordering::Greater => true,
        });
        let (files, left_out) = first_in_order(files, most);
        Self { base_commit, files, left_out }
    }
}

fn first_in_order(mut files: Vec<ChangedFile>, most: usize) -> (Vec<ChangedFile>, u64) {
    files.sort_by(|a, b| a.order().cmp(&b.order()));
    let left_out = files.split_off(files.len().min(most)).len();
    (files, u64::try_from(left_out).unwrap_or(u64::MAX))
}
