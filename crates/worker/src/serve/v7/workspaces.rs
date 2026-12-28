use protocol::client::ApiError;
use protocol::worker::workspaces::Workspaces;
use protocol::worker::{
    ArchivedGit, CaptureArchive, NamesGitHas, NamesGitHasReply, PrepareWorkspace, RemoveWorkspace, RestoreWorkspace,
    WorkspaceReady,
};
use rrpc::{Context, HandlerResult};

use super::super::worktrees;
use super::service::Service;
use super::worktree_reads::{Read, read};

impl Workspaces for Service {
    async fn names(&self, cx: Context, request: NamesGitHas) -> HandlerResult<Result<NamesGitHasReply, ApiError>> {
        cx.reply(worktrees::names_git_has(&self.state, request).await)
    }

    async fn prepare(&self, cx: Context, request: PrepareWorkspace) -> HandlerResult<Result<WorkspaceReady, ApiError>> {
        cx.reply(worktrees::prepare(&self.state, request).await)
    }

    fn capture(&self, _: Context, request: CaptureArchive) -> impl Future<Output = rrpc::Result<Read<ArchivedGit>>> {
        let state = self.state.clone();
        read(async move { worktrees::capture_archive(&state, request).await })
    }

    async fn restore(&self, cx: Context, request: RestoreWorkspace) -> HandlerResult<Result<(), ApiError>> {
        let held = request.archived.clone();
        cx.reply(worktrees::restore(&self.state, request, self.fetch_any(held.as_ref())).await)
    }

    async fn remove(&self, cx: Context, request: RemoveWorkspace) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(worktrees::remove(&self.state, request).await)
    }
}
