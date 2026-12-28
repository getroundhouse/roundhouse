//! A worktree's changes and branches as they move. A watch ends with its subscription, when another of the same
//! worktree replaces it, and when the worker starts removing the worktree, since on Windows an open folder can't be
//! removed. One asked for during a removal starts once that has ended.

use super::worktree_reads::READ_WITHIN;
use super::{SummarizeChanges, WatchBranches};
use crate::model::{Branches, ChangeSummary};

#[rrpc::service]
pub trait WorktreeWatches {
    /// Starts once the worktree is being watched, and sends each summary that differs from the last: once the files
    /// have been still for 100 ms or changing for a second, and every few minutes regardless. `None` while the changes
    /// can't be read.
    #[subscription(read_timeout = READ_WITHIN)]
    fn changes(request: SummarizeChanges) -> State<Option<ChangeSummary>, Option<ChangeSummary>>;

    /// Starts with `None` if they can't be read yet. A later read that fails leaves them as they were.
    #[subscription(read_timeout = READ_WITHIN)]
    fn branches(request: WatchBranches) -> State<Option<Branches>, Option<Branches>>;
}
