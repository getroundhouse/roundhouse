use std::sync::Arc;

use protocol::client::{ApiError, files, workspaces};
use protocol::model::{
    ByteRange, CommitId, FileContents, FileDiff, FileOpened, FilePages, FileRange, GitDiff, GitStatus, WorkspaceId,
    WorktreeFiles,
};
use protocol::worker;

use super::Hub;

impl Hub {
    pub(crate) async fn workspace_status(self: &Arc<Self>, id: WorkspaceId) -> Result<GitStatus, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        worktree.link().call(worker::GitStatus { path: worktree.path().to_owned() }).await
    }

    pub(crate) async fn workspace_diff(self: &Arc<Self>, id: WorkspaceId) -> Result<GitDiff, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let (path, base_ref) = (worktree.path().to_owned(), worktree.workspace().base_ref.clone());
        worktree.link().call(worker::GitDiff { path, base_ref }).await
    }

    pub(crate) async fn workspace_file_diff(
        self: &Arc<Self>,
        asked: workspaces::WorkspaceFileDiff,
    ) -> Result<FileDiff, ApiError> {
        let workspaces::WorkspaceFileDiff { id, path: file, untracked, from, first_line } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let (path, base_ref) = (worktree.path().to_owned(), worktree.workspace().base_ref.clone());
        // A worker from before `untracked` reads it as absent, so it answers with the tracked entry, as it always has.
        worktree.link().call(worker::DiffFile { path, base_ref, file, untracked, from, first_line }).await
    }

    pub(crate) async fn workspace_files(self: &Arc<Self>, id: WorkspaceId) -> Result<WorktreeFiles, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::ListFiles { path }).await
    }

    pub(crate) async fn workspace_folder_read(
        self: &Arc<Self>,
        id: WorkspaceId,
        folder: String,
    ) -> Result<WorktreeFiles, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FolderRead { path, folder }).await
    }

    pub(crate) async fn workspace_file_read(
        self: &Arc<Self>,
        id: WorkspaceId,
        file: String,
    ) -> Result<FileContents, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FileRead { path, file }).await
    }

    /// A worker older than this refuses it as unsupported, which the client is told.
    pub(crate) async fn workspace_file_read_range(
        self: &Arc<Self>,
        id: WorkspaceId,
        file: String,
        range: ByteRange,
    ) -> Result<FileRange, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let (start, length) = (range.start(), range.length());
        worktree.link().call(worker::FileReadRange { path, file, start, length }).await
    }

    pub(crate) async fn workspace_file_read_at(
        self: &Arc<Self>,
        id: WorkspaceId,
        commit: CommitId,
        file: String,
    ) -> Result<FileContents, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FileReadAt { path, commit, file }).await
    }

    pub(crate) async fn workspace_file_open_at(
        self: &Arc<Self>,
        id: WorkspaceId,
        commit: CommitId,
        file: String,
    ) -> Result<FileOpened, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FileOpenAt { path, commit, file }).await
    }

    pub(crate) async fn workspace_file_pages(
        self: &Arc<Self>,
        asked: files::WorkspaceFilePages,
    ) -> Result<FilePages, ApiError> {
        let files::WorkspaceFilePages { id, commit, path: file, page_lines, pages } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FilePages { path, commit, file, page_lines, pages }).await
    }
}
