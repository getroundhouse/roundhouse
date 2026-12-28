use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRestore, WorkspacesClient};
use protocol::client::{Outcome, Reply};
use protocol::model::{ClientRequestId, NewWorkspaceDraftToKeep, Workspace, WorkspaceId};
use rrpc::{Command, CommandReply, Error, Message};

use super::{Connection, Result};
use crate::Hub;
use crate::runtime::AppTasks;

impl Hub {
    /// Admits one command on the caught-up connection. Dropping the reply stops observation only.
    /// Before delivery, apply returned records to the feed still owned by that connection.
    pub fn send_workspace<T: Message + Reply>(
        &self,
        call: impl FnOnce(WorkspacesClient) -> Command<Outcome<T>>,
    ) -> CommandReply<Outcome<T>> {
        let Ok(connection) = self.ready() else { return CommandReply::failed(Error::Disconnected) };
        connection.send_workspace(call)
    }

    /// A new ID for [`NewWorkspaceCreate::workspace_id`], which the hub gives the workspace, so a client can show it
    /// before the hub answers. `None` if this hub would choose another or isn't connected: ask without one, and take
    /// the ID from the reply.
    pub fn new_workspace_id(&self) -> Option<WorkspaceId> {
        self.ready().ok()?.new_workspace_id()
    }

    /// For a creation with nothing typed to save first. Fails with [`Error::Disconnected`] rather than send an ID from
    /// [`Self::new_workspace_id`] to an older hub that has connected since.
    pub fn create_workspace(&self, request: NewWorkspaceCreate) -> CommandReply<Outcome<NewWorkspaceMade>> {
        let Ok(connection) = self.ready() else { return CommandReply::failed(Error::Disconnected) };
        connection.create_workspace(request)
    }

    /// Register before returning so Quit covers both saving the dialog and submitting its contents.
    /// Dropping the observer leaves both steps running. A reconnect never repeats the command.
    /// Refuses an older hub as [`Self::create_workspace`] does.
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
            connection.create_workspace(request).await
        });
        async move { creating.await.map_err(|_| Error::Disconnected)? }
    }
}

impl Connection {
    // Goes at client protocol 8. Early Client 7 hubs choose every workspace's ID.
    fn takes_workspace_ids(&self) -> bool {
        self.ready_application().is_ok_and(|app| app.rpc.takes_workspace_ids)
    }

    fn new_workspace_id(&self) -> Option<WorkspaceId> {
        self.takes_workspace_ids().then(|| uuid::Uuid::new_v4().to_string().into())
    }

    fn create_workspace(&self, request: NewWorkspaceCreate) -> CommandReply<Outcome<NewWorkspaceMade>> {
        if request.workspace_id.is_some() && !self.takes_workspace_ids() {
            return CommandReply::failed(Error::Disconnected);
        }
        self.send_workspace(|api| api.create(request))
    }

    fn send_workspace<T: Message + Reply>(
        &self,
        call: impl FnOnce(WorkspacesClient) -> Command<Outcome<T>>,
    ) -> CommandReply<Outcome<T>> {
        let connection = self.clone();
        self.send(call).map(move |answer| {
            if let Ok(Outcome::Response(record)) = &answer {
                connection.fold(record);
            }
            answer
        })
    }

    pub fn new_workspace_create(
        &self,
        made_of: &NewWorkspaceDraftToKeep,
        client_request_id: ClientRequestId,
    ) -> Result<NewWorkspaceMade> {
        let request = NewWorkspaceCreate {
            section: None,
            made_of: made_of.clone(),
            client_request_id,
            workspace_id: self.new_workspace_id(),
        };
        self.create_workspace(request).wait()?.into_result().map_err(Into::into)
    }

    pub fn workspace_archive(&self, id: &WorkspaceId, force: bool) -> Result<Workspace> {
        let request = WorkspaceArchive { id: id.clone(), force };
        self.send_workspace(|api| api.archive(request)).wait()?.into_result().map_err(Into::into)
    }

    pub fn workspace_restore(&self, id: &WorkspaceId) -> Result<Workspace> {
        let request = WorkspaceRestore { id: id.clone() };
        self.send_workspace(|api| api.restore(request)).wait()?.into_result().map_err(Into::into)
    }
}
