use std::collections::HashMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use protocol::model::{Branches, ChangeSummary};
use protocol::worker::{SummarizeChanges, WatchBranches};
use tokio::task::JoinHandle;

use super::super::State;
use crate::latest::{Following, Latest, latest};
use crate::{branch_watch, changes_watch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Of {
    Changes,
    Branches,
}

/// One of each for a worktree, so an earlier one never holds the OS's watches beside the one that replaces it. Each
/// ends once nobody follows it.
#[derive(Default)]
pub(in super::super) struct Watches(pub(super) Mutex<HashMap<(PathBuf, Of), JoinHandle<()>>>);

impl Watches {
    /// Returns once both have let go of the worktree's folders, since on Windows a watch's open handle on a folder can
    /// keep it from being removed, as `docs/reference/file-watching.md` says.
    pub(super) async fn stop(&self, worktree: &Path) {
        self.end(worktree, Of::Changes).await;
        self.end(worktree, Of::Branches).await;
    }

    async fn end(&self, worktree: &Path, of: Of) {
        let watching = self.0.lock().remove(&(worktree.to_path_buf(), of));
        if let Some(watching) = watching {
            watching.abort();
            // Its stopping is the error, and a panic in it has ended it too.
            let _ = watching.await;
        }
    }

    /// Called with the worktree's move held, so no other starts between the earlier one's end and this.
    async fn start<T, W>(&self, worktree: &Path, of: Of, watching: impl FnOnce(Latest<T>) -> W) -> Following<T>
    where
        T: Default + PartialEq + Send + Sync + 'static,
        W: Future<Output = ()> + Send + 'static,
    {
        self.end(worktree, of).await;
        let (latest, following) = latest();
        let unfollowed = latest.unfollowed();
        let watching = watching(latest);
        let watching = tokio::spawn(async move {
            tokio::select! {
                () = unfollowed => {}
                () = watching => {}
            }
        });
        let mut watches = self.0.lock();
        watches.retain(|_, watching| !watching.is_finished());
        watches.insert((worktree.to_path_buf(), of), watching);
        following
    }
}

/// Starts once any removal or restore of the worktree has ended.
pub(in super::super) async fn watch_changes(
    state: &State,
    asked: SummarizeChanges,
) -> Following<Option<ChangeSummary>> {
    let worktree = PathBuf::from(&asked.path);
    let _alone = state.moves.alone(&worktree).await;
    let (gives, changes) = (state.gives(), state.changes.clone());
    let base_changed = state.base_changed.subscribe();
    state
        .watches
        .start(&worktree, Of::Changes, |latest| changes_watch::watch(gives, changes, asked, latest, base_changed))
        .await
}

/// Starts once any removal or restore of the worktree has ended.
pub(in super::super) async fn watch_branches(state: &State, asked: WatchBranches) -> Following<Option<Branches>> {
    let worktree = PathBuf::from(asked.path);
    let _alone = state.moves.alone(&worktree).await;
    let gives = state.gives();
    let watching = |latest| branch_watch::watch(gives, worktree.clone(), latest);
    state.watches.start(&worktree, Of::Branches, watching).await
}
