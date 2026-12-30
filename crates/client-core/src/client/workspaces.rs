use protocol::client::Outcome;
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRestore, WorkspacesClient};
use protocol::model::{NewWorkspaceDraftToKeep, SectionId, WorkspaceId};
use rrpc::Error;

use super::{Connection, Result};
use crate::Hub;
use crate::runtime::AppTasks;

/// Choose both IDs once so a pending workspace can appear in the sidebar before the hub records it.
pub fn new_workspace_request(made_of: NewWorkspaceDraftToKeep, section: Option<SectionId>) -> NewWorkspaceCreate {
    NewWorkspaceCreate {
        made_of,
        section,
        client_request_id: super::new_request_id(),
        workspace_id: uuid::Uuid::new_v4().to_string().into(),
    }
}

impl Hub {
    /// Register before returning so Quit covers both saving the dialog and submitting its contents.
    /// Dropping the observer leaves both steps running. A reconnect never repeats the command.
    pub fn create_after_drafts(
        &self,
        tasks: &AppTasks,
        request: NewWorkspaceCreate,
    ) -> impl Future<Output = rrpc::Result<Outcome<NewWorkspaceMade>>> + use<> {
        let (round, connection) = self.connection_round();
        let kept = self.drafts().flushed();
        let hub = self.clone();
        let creating = tasks.submit(async move {
            let connection = connection.ok_or(Error::Disconnected)?;
            kept.recv_async().await.map_err(|_| Error::Disconnected)?;
            if hub.has_left(round, false) {
                return Err(Error::Disconnected);
            }
            connection.send(|api: WorkspacesClient| api.create(request)).await
        });
        async move { creating.await.map_err(|_| Error::Disconnected)? }
    }
}

impl Connection {
    pub fn workspace_archive(&self, id: &WorkspaceId, force: bool) -> Result<()> {
        let request = WorkspaceArchive { id: id.clone(), force };
        self.send(|api: WorkspacesClient| api.archive(request)).wait()?.into_result().map_err(Into::into)
    }

    pub fn workspace_restore(&self, id: &WorkspaceId) -> Result<()> {
        let request = WorkspaceRestore { id: id.clone() };
        self.send(|api: WorkspacesClient| api.restore(request)).wait()?.into_result().map_err(Into::into)
    }
}
