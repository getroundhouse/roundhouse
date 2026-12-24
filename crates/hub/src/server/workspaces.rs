use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::titles::RenameOutcome;
use protocol::client::workspaces::{
    WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRename, WorkspaceRestore, Workspaces,
};
use protocol::client::{ApiError, Outcome};
use protocol::model::Workspace;
use rrpc::{Context, HandlerResult, Message};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;
use crate::store::TitleTarget;

impl Workspaces for Service {
    async fn rename(&self, cx: Context, request: WorkspaceRename) -> HandlerResult<RenameOutcome> {
        self.rename_title(cx, TitleTarget::Workspace(request.id), &request.title).await
    }

    async fn create(&self, cx: Context, request: NewWorkspaceCreate) -> HandlerResult<Outcome<NewWorkspaceMade>> {
        let change = self.hub.new_workspace_create(request.made_of, request.client_request_id, request.section);
        self.change_workspace(cx, Box::pin(change)).await
    }

    async fn archive(&self, cx: Context, request: WorkspaceArchive) -> HandlerResult<Outcome<Workspace>> {
        self.change_workspace(cx, Box::pin(self.hub.workspace_archive(request.id, request.force))).await
    }

    async fn restore(&self, cx: Context, request: WorkspaceRestore) -> HandlerResult<Outcome<Workspace>> {
        self.change_workspace(cx, Box::pin(self.hub.workspace_restore(request.id))).await
    }

    async fn regenerate_title(
        &self,
        cx: Context,
        request: WorkspaceRegenerateTitle,
    ) -> HandlerResult<Outcome<Workspace>> {
        self.change_workspace(cx, self.hub.workspace_regenerate_title(request.id)).await
    }
}

impl Service {
    async fn change_workspace<T: Message>(
        &self,
        cx: Context,
        change: impl Future<Output = Result<T, ApiError>>,
    ) -> HandlerResult<Outcome<T>> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        // Once started, the hub must finish or put the workspace back even if the caller leaves.
        let _count = Counted::request(&self.hub);
        let result = change.await;
        self.access.authorize().map_err(|e| failure(e.code))?;
        cx.reply(result.into())
    }
}
