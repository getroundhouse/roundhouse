use std::sync::Arc;
use std::time::Duration;

use protocol::model::{Branches, Head, Upstream, WorkspaceId};
use protocol::worker::ReadBranches;
use tracing::{debug, warn};

use super::super::Hub;
use super::super::pull_requests::When;
use super::super::ready::ReadyWorkspace;
use crate::hub::observations::{WorkerWord, WorkspaceBranches};
use crate::worker_link::WorkerLink;

/// A worker reads the branches in milliseconds. Hitting this means something is wrong with it.
const FIRST_READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moved {
    Switched,
    Pushed,
}

impl Hub {
    /// Waits until the hub has kept what the branches are now, so it knows which branch a worktree that's just come
    /// back is on before it's announced.
    pub(in super::super) async fn read_branches_now(self: &Arc<Self>, ready: &ReadyWorkspace, link: &Arc<WorkerLink>) {
        let id = ready.id();
        let read = link.call(ReadBranches { path: ready.path().to_owned() });
        match tokio::time::timeout(FIRST_READ_TIMEOUT, read).await {
            Ok(Ok(branches)) => {
                if let Some(word) = self.worker_word(id, link) {
                    self.branches_read(id, &word, branches).await;
                }
            }
            Ok(Err(e)) => {
                debug!(
                    name: "branches.first_unread",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't read the branches"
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

    pub(in super::super) async fn branches_read(
        self: &Arc<Self>,
        id: &WorkspaceId,
        word: &WorkerWord<'_>,
        branches: Branches,
    ) {
        let before = self.observations.value_of::<WorkspaceBranches>(id);
        word.read::<WorkspaceBranches>(id.clone(), branches.clone(), self.now_ms()).await;
        // Nothing was known before, as after the hub's cache was emptied, so the pull request is read now it can be.
        let Some(before) = before else { return self.read_pull_request_after_move(id, When::Always) };
        match moved(&before, &branches) {
            Some(Moved::Switched) => self.read_pull_request_after_move(id, When::OnAnotherBranch),
            Some(Moved::Pushed) => self.read_pull_request_after_move(id, When::Always),
            None => {}
        }
    }

    pub(crate) async fn branches_known(&self, id: &WorkspaceId, branches: Branches) {
        self.observation_read::<WorkspaceBranches>(id.clone(), branches, self.now_ms()).await;
    }

    /// `None` until its worker has said them since the hub's cache was emptied.
    pub(crate) fn branches_of(&self, id: &WorkspaceId) -> Option<Branches> {
        self.observations.value_of::<WorkspaceBranches>(id)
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
