use protocol::client::workspaces::{DetailChange, WorkspaceDetail, WorkspaceTerminals};
use protocol::model::WorkspaceId;
use rrpc::{Context, Feed};

use super::rpc::Service;
use super::watch_rows::replacement;
use crate::hub::{
    Followed, WorkspaceBranches, WorkspaceChanges, WorkspacePullRequest, WorkspacePullRequestDetail,
    WorkspaceRepositoryUnseen, WorkspaceWorkerBuild,
};
use crate::store::{StoreError, View};

impl Service {
    pub(super) async fn workspace_detail(
        &self,
        cx: Context,
        id: WorkspaceId,
    ) -> rrpc::Result<Feed<WorkspaceDetail, DetailChange>> {
        let hub = self.hub.clone();
        let followed = Some(Followed::Workspace(id.clone()));
        self.follow_rows(
            cx,
            View::Detail(id.clone()),
            followed,
            move |store, _| {
                Ok(WorkspaceDetail {
                    changes: hub.observation::<WorkspaceChanges>(&id),
                    branches: hub.observation::<WorkspaceBranches>(&id),
                    summary: hub.observation::<WorkspacePullRequest>(&id),
                    pull_request: hub.observation::<WorkspacePullRequestDetail>(&id),
                    unseen: hub.observation::<WorkspaceRepositoryUnseen>(&id),
                    build: hub.observation::<WorkspaceWorkerBuild>(&id),
                    can_compare: Some(true),
                    ..store.workspace_detail(&id).map_err(gone)?
                })
            },
            WorkspaceDetail::changes,
        )
        .await
    }

    pub(super) async fn workspace_terminals(
        &self,
        cx: Context,
        id: WorkspaceId,
    ) -> rrpc::Result<Feed<WorkspaceTerminals, WorkspaceTerminals>> {
        let hub = self.hub.clone();
        self.watch_rows(
            cx,
            View::Terminals(id.clone()),
            move |store, _| {
                store.get_workspace(&id).map_err(gone)?;
                Ok(WorkspaceTerminals { terminals: hub.workspace_terminals(&id), id: id.clone() })
            },
            replacement,
        )
        .await
    }
}

/// A read of a workspace that's gone ends, rather than failing as if the hub couldn't read it.
fn gone(error: StoreError) -> StoreError {
    if matches!(error, StoreError::NotFound { .. }) { StoreError::WorkspaceGone } else { error }
}
