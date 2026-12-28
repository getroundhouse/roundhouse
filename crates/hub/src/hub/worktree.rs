use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, files, workspaces};
use protocol::model::{
    ByteRange, CommitId, FileContents, FileDiff, FileOpened, FilePages, FilePatched, FileRange, WorkspaceId,
    WorktreeFile, WorktreeFiles,
};
use protocol::worker;

use super::Hub;

impl Hub {
    pub(crate) async fn workspace_file_diff(
        self: &Arc<Self>,
        asked: workspaces::WorkspaceFileDiff,
    ) -> Result<FileDiff, ApiError> {
        let workspaces::WorkspaceFileDiff { id, path: file, untracked, from, first_line } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let (path, base_ref) = (worktree.path().to_owned(), worktree.workspace().base_ref.clone());
        let diff = worker::DiffFile { path, base_ref, file, untracked, from, first_line };
        worktree.link().call(diff).await
    }

    pub(crate) async fn workspace_files(self: &Arc<Self>, id: WorkspaceId) -> Result<WorktreeFiles, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let mut listed = worktree.link().call(worker::ListFiles { path }).await;
        // Git names a broken link inside .git/worktrees. Check the original folder only after a failed read.
        if let Err(error) = &mut listed
            && error.code == ErrorCode::Worker
            && let Ok(placement) = self.workspace_placement(&id).await
            && let Some(path) = placement.source.checkout().map(std::path::PathBuf::from)
            && matches!(tokio::task::spawn_blocking(move || path.try_exists()).await, Ok(Ok(false)))
        {
            error.message =
                "the project folder is missing. Put it back in its original location so Git can read this workspace."
                    .into();
        }
        listed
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
        file: protocol::model::FilePath,
    ) -> Result<WorktreeFile, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::FileRead { path, file }).await
    }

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

    /// After no answer the save may still be made, which the client is told.
    pub(crate) async fn workspace_file_patch(
        self: &Arc<Self>,
        asked: files::WorkspaceFilePatch,
    ) -> Result<FilePatched, ApiError> {
        let files::WorkspaceFilePatch { id, path: file, patch: hunks, made_from } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let (patch, _offer) = worktree.link().hold(hunks)?;
        let request = worker::FilePatch { path: worktree.path().to_owned(), file, patch, made_from };
        worktree.link().call(request).await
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
        let read = worker::FilePages { path, commit, file, page_lines, pages };
        worktree.link().call(read).await
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::files;
    use protocol::model::{FilePatched, TextHash};
    use protocol::worker::FilePatch;

    use crate::hub::stand_in_workers::hub_with_stand_in_workers;

    #[tokio::test]
    async fn a_patch_goes_to_the_workspace_s_worker_for_its_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        asked.on(|_: &FilePatch| Some(Ok(FilePatched::AppliedOverChanges)));
        let (patch, made_from) = ("@@ -1 +1 @@\n-one\n+1\n".to_owned(), TextHash::of("one\n"));

        let saving = files::WorkspaceFilePatch {
            id: "w".into(),
            path: "a.txt".into(),
            patch: patch.clone(),
            made_from: made_from.clone(),
        };
        let patched = hub.workspace_file_patch(saving).await;

        assert_eq!(patched.unwrap(), FilePatched::AppliedOverChanges);
        let sent = asked.requests::<FilePatch>().pop().unwrap();
        assert_eq!((sent.path.as_str(), sent.file, sent.made_from), ("/w", "a.txt".into(), made_from));
        assert_eq!(asked.worker(&"w".into()).patches(), [patch]);
    }
}
