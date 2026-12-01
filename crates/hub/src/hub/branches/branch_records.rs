use super::super::Hub;
use super::super::pull_requests::When;
use super::super::ready::ReadyWorkspace;
use crate::hub::observations::{ChildWorktreeBranches, ChildWorktreeKey, WorkerWord, WorkspaceBranches};
use crate::store::now_ms;
use crate::worker_link::WorkerLink;
use protocol::model::{Branches, ChildWorktreeId, Head, Upstream, WorkspaceId};
use protocol::worker::{WatchBranches, WorkerFrame};
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, warn};

/// A worker reads the branches in milliseconds. Hitting this means something is wrong with it.
const FIRST_READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moved {
    Switched,
    Pushed,
}

impl Hub {
    /// Asks the worker to watch the workspace's branches, without waiting: it answers only that it's watching, and what
    /// it sees comes in frames of its own.
    pub(in super::super) async fn watch_branches(self: &Arc<Self>, ready: &ReadyWorkspace, link: &Arc<WorkerLink>) {
        self.branches_kept_current(ready.id(), link).await;
        let path = ready.path().to_owned();
        if let Err(e) = link.send(WatchBranches { path }).await {
            debug!(
                name: "branches.watch_unasked",
                workspace_id = %ready.id(),
                error = e.message,
                "Couldn't ask the worker to watch the branches"
            );
        }
        self.settle_children_later(ready.id(), link);
        self.changes_watching_soon(ready.id());
    }

    /// Waits until the hub has kept what the branches are now, so it knows which branch a worktree that's just come
    /// back is on before it's announced.
    pub(in super::super) async fn watch_branches_from_now(
        self: &Arc<Self>,
        ready: &ReadyWorkspace,
        link: &Arc<WorkerLink>,
    ) {
        self.settle_children_later(ready.id(), link);
        self.branches_kept_current(ready.id(), link).await;
        let path = ready.path().to_owned();
        let first = tokio::time::timeout(FIRST_READ_TIMEOUT, link.call(WatchBranches { path })).await;
        let id = ready.id();
        match first {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                debug!(
                    name: "branches.watch_unasked",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't ask the worker to watch the branches"
                );
            }
            Err(_) => {
                warn!(
                    name: "branches.first_read_late",
                    workspace_id = %id,
                    within = ?FIRST_READ_TIMEOUT,
                    "A worker didn't read the branches in time"
                );
            }
        }
    }

    /// Takes in a frame of branches, only from the workspace's current worker, since a replaced one may still have
    /// frames on the way. Gives back a frame that isn't of branches.
    pub(crate) async fn branches_frame(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        frame: WorkerFrame,
    ) -> Option<WorkerFrame> {
        if let WorkerFrame::Branches { branches } = frame {
            if let Some(word) = self.worker_word(id, link) {
                self.branches_read(id, &word, branches).await;
                // Its first word of them, as the hub takes it on, or a checkout, a rebase or a reset, which can change
                // what the worktree adds and removes against its base.
                self.read_lines(id, link);
            }
            return None;
        }
        if let WorkerFrame::ChildBranches { path, branches } = frame {
            if let Some(word) = self.worker_word(id, link) {
                self.child_branches_read(id, &word, path, branches).await;
            }
            return None;
        }
        Some(frame)
    }

    async fn child_branches_read(&self, id: &WorkspaceId, word: &WorkerWord<'_>, path: String, branches: Branches) {
        let owned = id.clone();
        let child = match self.blocking(move |store| store.child_at(&owned, &path)).await {
            Ok(Some(child)) => child,
            Ok(None) => return,
            Err(e) => {
                return debug!(
                    name: "branches.worktree_unfound",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't find the worktree whose branches were read"
                );
            }
        };
        let of = ChildWorktreeKey { workspace_id: id.clone(), id: child.id };
        word.read::<ChildWorktreeBranches>(of, branches, now_ms()).await;
    }

    pub(in super::super) async fn child_branches_known(
        &self,
        id: &WorkspaceId,
        child: ChildWorktreeId,
        branches: Branches,
    ) {
        let of = ChildWorktreeKey { workspace_id: id.clone(), id: child };
        self.observation_read::<ChildWorktreeBranches>(of, branches, now_ms()).await;
    }

    async fn branches_read(self: &Arc<Self>, id: &WorkspaceId, word: &WorkerWord<'_>, branches: Branches) {
        let before = self.observations.value_of::<WorkspaceBranches>(id);
        word.read::<WorkspaceBranches>(id.clone(), branches.clone(), now_ms()).await;
        // Nothing was known before, as after the hub's cache was emptied, so the pull request is read now it can be.
        let Some(before) = before else { return self.read_pull_request_after_move(id, When::Always) };
        match moved(&before, &branches) {
            Some(Moved::Switched) => self.read_pull_request_after_move(id, When::OnAnotherBranch),
            Some(Moved::Pushed) => self.read_pull_request_after_move(id, When::Always),
            None => {}
        }
    }

    pub(crate) async fn branches_known(&self, id: &WorkspaceId, branches: Branches) {
        self.observation_read::<WorkspaceBranches>(id.clone(), branches, now_ms()).await;
    }

    /// `None` until its worker has said them since the hub's cache was emptied.
    pub(crate) fn branches_of(&self, id: &WorkspaceId) -> Option<Branches> {
        self.observations.value_of::<WorkspaceBranches>(id)
    }

    #[cfg(test)]
    pub(crate) fn keep_branches_as_read(&self, id: &WorkspaceId, branches: Branches, read_at_ms: i64) {
        self.observations.keep_as_read::<WorkspaceBranches>(id.clone(), branches, read_at_ms);
    }

    async fn branches_kept_current(&self, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        let Some(word) = self.worker_word(id, link) else { return };
        word.keeps::<WorkspaceBranches>(id.clone()).await;
    }
}

/// A push changes where the branch is pushed, or brings the worktree's copy of its upstream up to the branch's own
/// commit, which hasn't moved. So a fetch, a commit and a pull aren't pushes, and GitHub has nothing new of the branch.
pub(super) fn moved(before: &Branches, after: &Branches) -> Option<Moved> {
    if !matches!(after.head, Head::Branch { .. }) {
        return None;
    }
    if before.head != after.head {
        return Some(Moved::Switched);
    }
    // The same branch on both sides, since HEAD is.
    let (was, is) = (before.checked_out()?, after.checked_out()?);
    let (was_pushed, is_pushed) = (was.upstream.as_ref(), is.upstream.as_ref());
    let to = |upstream: &Upstream| (upstream.remote.clone(), upstream.name.clone());
    let elsewhere = was_pushed.map(to) != is_pushed.map(to);
    let caught_up = was.tip == is.tip
        && is_pushed.is_some_and(|pushed| {
            pushed.tip.as_ref() == Some(&is.tip) && was_pushed.map(|was| &was.tip) != Some(&pushed.tip)
        });
    (elsewhere || caught_up).then_some(Moved::Pushed)
}
