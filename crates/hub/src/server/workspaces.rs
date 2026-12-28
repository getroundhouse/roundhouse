use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::titles::RenameOutcome;
use protocol::client::workspaces::{
    RunningSetup, SetupProgress, SkipSetupRefusal, WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRename,
    WorkspaceRestore, Workspaces,
};
use protocol::client::{ApiError, ErrorCode, Outcome};
use protocol::model::{SetupAttempt, Workspace, WorkspaceId};
use rrpc::{Change, Context, Error, Feed, HandlerResult, Message};
use tokio::sync::watch;

use super::chats::gone;
use super::lists::failure;
use super::rpc::Service;
use crate::hub::Counted;
use crate::lifecycle::View;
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

    async fn running_setup(&self, _cx: Context, id: WorkspaceId) -> rrpc::Result<Feed<SetupProgress, SetupProgress>> {
        self.access.registered()?;
        let owner = self.hub.workspace_lifecycle(&id).await.map_err(|e| gone(&e.into()))?;
        let mut view = owner.view();
        let current = progress(&mut view);
        Ok(Feed::new(current, 0).follow(Watching { service: self.clone(), view, current, sent: 0 }))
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
    async fn change_workspace<T: Message>(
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

fn progress(view: &mut watch::Receiver<View>) -> SetupProgress {
    let view = view.borrow_and_update();
    let running = |attempt| RunningSetup { attempt, skipping: view.skipping_setup() };
    SetupProgress { running: view.setup_attempt().map(running) }
}

struct Watching {
    service: Service,
    view: watch::Receiver<View>,
    current: SetupProgress,
    sent: u64,
}

impl rrpc::FeedSource<SetupProgress> for Watching {
    async fn next(&mut self) -> rrpc::Result<Change<SetupProgress>> {
        let mut revoked = self.service.access.revoked().clone();
        loop {
            tokio::select! {
                biased;
                ended = revoked.wait_for(|v| *v) => return Err(if ended.is_ok() { Error::Unauthorized } else { Error::Unavailable }),
                changed = self.view.changed() => changed.map_err(|_| Error::Disconnected)?,
            }
            let now = progress(&mut self.view);
            if now != self.current {
                self.service.access.registered()?;
                self.current = now;
                self.sent += 1;
                return Ok(Change::Value { value: now, through: self.sent });
            }
        }
    }
}
