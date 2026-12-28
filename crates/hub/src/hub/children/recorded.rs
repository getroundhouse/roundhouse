use protocol::client::ApiError;
use protocol::model::{ChildWorktree, WorkspaceId};
use protocol::worker::WorktreeThere;
use tracing::info;

use crate::hub::Hub;
use crate::worker_link::WorkerLink;

impl Hub {
    /// The workspace's other worktrees, without any that has gone, which can't keep the workspace from being archived.
    /// One the worker can't answer for may hold work, so it's among them.
    pub(in crate::hub) async fn children_there(
        &self,
        id: &WorkspaceId,
        link: &WorkerLink,
    ) -> Result<Vec<ChildWorktree>, ApiError> {
        let id = id.clone();
        let mut there = Vec::new();
        for child in self.blocking(move |store| store.children_of(&id)).await? {
            if link.call(WorktreeThere { path: child.path.clone() }).await != Ok(false) {
                there.push(child);
                continue;
            }
            info!(name: "child.gone", path = child.path, "A worktree on record has gone");
            self.blocking(move |store| store.child_removed(&child.id)).await?;
        }
        Ok(there)
    }
}
