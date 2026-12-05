use std::sync::Arc;

use protocol::client::{ApiError, files, workspaces};
use protocol::model::{
    ByteRange, CommitId, FileContents, FileDiff, FileOpened, FilePages, FilePatched, FileRange, GitDiff, GitStatus,
    WorkspaceId, WorktreeFiles,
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

    /// A worker older than this refuses it as unsupported, which the client is told.
    pub(crate) async fn workspace_file_patch(
        self: &Arc<Self>,
        asked: files::WorkspaceFilePatch,
    ) -> Result<FilePatched, ApiError> {
        let files::WorkspaceFilePatch { id, path: file, patch: hunks, made_from } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FilePatch { path, file, patch: hunks, made_from }).await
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::client::{ErrorCode, files};
    use protocol::model::{FilePatched, TextHash};
    use protocol::worker::{FilePatch, WorkerRequest, WorkerResponse};

    use super::super::tests::{hub_with_worktree, serving};
    use crate::worker_link::WorkerLink;

    fn asked() -> files::WorkspaceFilePatch {
        let patch = "@@ -1 +1 @@\n-one\n+1\n".to_string();
        files::WorkspaceFilePatch { id: "w".into(), path: "a.txt".into(), patch, made_from: TextHash::of("one\n") }
    }

    #[tokio::test]
    async fn a_patch_goes_to_the_workspace_s_worker_for_its_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let kept = sent.clone();
        serving(
            &hub,
            &WorkerLink::answering(move |request| {
                kept.lock().push(request);
                Some(Ok(WorkerResponse::FilePatched(FilePatched::AppliedOverChanges)))
            }),
        );

        let patched = hub.workspace_file_patch(asked()).await;

        assert_eq!(patched.unwrap(), FilePatched::AppliedOverChanges);
        let files::WorkspaceFilePatch { path: file, patch, made_from, .. } = asked();
        assert_eq!(*sent.lock(), [WorkerRequest::FilePatch(FilePatch { path: "/w".into(), file, patch, made_from })]);
    }

    #[tokio::test]
    async fn a_worker_older_than_patches_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let older = |_| Some(Err(protocol::client::ApiError::new(ErrorCode::Unsupported, "doesn't know that request")));
        serving(&hub, &WorkerLink::answering(older));

        let refused = hub.workspace_file_patch(asked()).await.unwrap_err();

        assert_eq!(refused.code, ErrorCode::Unsupported);
    }
}
