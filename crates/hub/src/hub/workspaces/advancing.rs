use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{WorkspaceId, WorkspaceStatus};
use tokio::task::JoinSet;
use tracing::{Instrument as _, error};

use crate::hub::Hub;
use crate::lifecycle::{Change, Input, WorkspaceHandle};
use crate::spans;
use crate::store::Store;

impl Hub {
    /// Saves the change, then tells everyone it concerns. `None` for a stale or competing one.
    pub(in crate::hub) async fn advance_workspace(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        input: Input,
    ) -> Result<Option<Change>, ApiError> {
        let Some(mut change) = owner.apply(input).await? else { return Ok(None) };
        if !change.announce {
            return Ok(Some(change));
        }
        self.work_changed();
        // Before it's announced, so no client is told of branches or changes in a worktree that has gone.
        if change.view.status == WorkspaceStatus::Archived {
            self.worktree_observations_gone(id).await;
        }
        self.announce_workspace(id).await;
        self.after_judging(std::mem::take(&mut change.news)).await;
        self.watches_changed(id);
        Ok(Some(change))
    }

    /// Finishes what an earlier hub left. A worker that's slow to answer holds up only its own workspace.
    pub(crate) async fn recover_workspaces(self: Arc<Self>) {
        let left = match self.blocking(Store::unfinished_workspaces).await {
            Ok(left) => left,
            Err(e) => {
                error!(name: "workspace.unfinished_unread", error = e.message, "Couldn't read the workspaces to recover");
                return;
            }
        };
        let mut recovering = JoinSet::new();
        recovering.spawn(self.clone().carry_on_starts());
        for id in left {
            let span = spans::workspace(&id);
            recovering.spawn(self.clone().recover_workspace(id).instrument(span));
        }
        recovering.join_all().await;
        self.tidy_bundles().await;
    }

    async fn recover_workspace(self: Arc<Self>, id: WorkspaceId) {
        let owner = match self.workspace_lifecycle(&id).await {
            Ok(owner) => owner,
            Err(e) => {
                error!(name: "workspace.unrecovered", workspace_id = %id, error = %e, "Couldn't recover a workspace");
                return;
            }
        };
        // Whoever claimed the workspace since this hub started is already seeing that through.
        let (action, setup) = owner.left();
        if action.is_some() {
            self.clone().see_through(id.clone(), owner.clone(), None).await;
        }
        if let Some(attempt) = setup {
            self.follow_setup(id, owner, attempt).await;
        }
    }
}
