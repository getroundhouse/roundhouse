use protocol::client::chat_lists::{WorkspaceChange, WorkspaceIndex};
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::titles::RenameRefusal;
use protocol::client::workspaces::{
    DetailChange, SkipSetupRefusal, WorkspaceArchive, WorkspaceDetail, WorkspaceRegenerateTitle, WorkspaceRename,
    WorkspaceRestore, WorkspaceTerminals, Workspaces,
};
use protocol::client::{ApiError, ErrorCode, Outcome};
use protocol::comparison::{BaseMenu, Compared, ComparedFile, DiffRange, UpdateBase};
use protocol::model::{FileDiff, SetupAttempt, WorkspaceId};
use rrpc::{Context, Feed, HandlerResult, Message};

use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;
use crate::store::TitleTarget;

impl Workspaces for Service {
    async fn list(&self, cx: Context) -> rrpc::Result<Feed<WorkspaceIndex, WorkspaceChange>> {
        self.workspace_list(cx).await
    }

    async fn detail(&self, cx: Context, id: WorkspaceId) -> rrpc::Result<Feed<WorkspaceDetail, DetailChange>> {
        self.workspace_detail(cx, id).await
    }

    async fn terminals(
        &self,
        cx: Context,
        id: WorkspaceId,
    ) -> rrpc::Result<Feed<WorkspaceTerminals, WorkspaceTerminals>> {
        self.workspace_terminals(cx, id).await
    }

    async fn bases(&self, cx: Context, id: WorkspaceId, query: String) -> HandlerResult<Outcome<BaseMenu>> {
        self.workspace_request(cx, self.hub.bases(id, query)).await
    }

    async fn compare(&self, cx: Context, id: WorkspaceId, range: DiffRange) -> HandlerResult<Outcome<Compared>> {
        self.workspace_request(cx, self.hub.compare(id, range)).await
    }

    async fn compared_file(
        &self,
        cx: Context,
        id: WorkspaceId,
        file: ComparedFile,
    ) -> HandlerResult<Outcome<FileDiff>> {
        self.workspace_request(cx, self.hub.compared_file(id, file)).await
    }

    async fn update_base(&self, cx: Context, id: WorkspaceId, request: UpdateBase) -> HandlerResult<Outcome<()>> {
        self.workspace_request(cx, self.hub.update_base(id, request)).await
    }

    async fn rename(&self, cx: Context, request: WorkspaceRename) -> HandlerResult<Result<(), RenameRefusal>> {
        self.rename_title(cx, TitleTarget::Workspace(request.id), &request.title).await
    }

    async fn create(&self, cx: Context, request: NewWorkspaceCreate) -> HandlerResult<Outcome<NewWorkspaceMade>> {
        self.workspace_request(cx, Box::pin(self.hub.new_workspace_create(self.access.key.clone(), request))).await
    }

    async fn archive(&self, cx: Context, request: WorkspaceArchive) -> HandlerResult<Outcome<()>> {
        #[cfg(feature = "testing")]
        self.wait_reply(cx.method().name).await;
        self.workspace_request(cx, async { self.hub.workspace_archive(request.id, request.force).await.map(drop) })
            .await
    }

    async fn restore(&self, cx: Context, request: WorkspaceRestore) -> HandlerResult<Outcome<()>> {
        self.workspace_request(cx, async { self.hub.workspace_restore(request.id).await.map(drop) }).await
    }

    async fn regenerate_title(&self, cx: Context, request: WorkspaceRegenerateTitle) -> HandlerResult<Outcome<()>> {
        self.workspace_request(cx, async { self.hub.workspace_regenerate_title(request.id).await.map(drop) }).await
    }

    async fn skip_setup(
        &self,
        cx: Context,
        id: WorkspaceId,
        attempt: SetupAttempt,
    ) -> HandlerResult<Result<(), SkipSetupRefusal>> {
        let _count = Counted::request(&self.hub);
        self.access.registered()?;
        cx.reply(match self.hub.skip_setup(&id, attempt).await {
            Ok(()) => Ok(()),
            Err(e) if e.code == ErrorCode::NotFound => Err(SkipSetupRefusal::NoWorkspace),
            Err(e) => return Err(failure(e.code)),
        })
    }
}

impl Service {
    async fn workspace_request<T: Message>(
        &self,
        cx: Context,
        change: impl Future<Output = Result<T, ApiError>>,
    ) -> HandlerResult<Outcome<T>> {
        self.access.registered()?;
        // Once started, the hub must finish or put the workspace back even if the caller leaves.
        let _count = Counted::request(&self.hub);
        let result = change.await;
        self.access.authorize()?;
        cx.reply(result.into())
    }
}
