use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, files, workspaces};
use protocol::model::{
    ByteRange, CommitId, FileContents, FileDiff, FileOpened, FilePages, FilePatched, FileRange, WorkspaceId,
    WorktreeFile, WorktreeFiles,
};
use protocol::worker;

use super::Hub;
use crate::worker_link::{READ_ANSWERED_WITHIN, SAVE_ANSWERED_WITHIN};

impl Hub {
    pub(crate) async fn workspace_file_diff(
        self: &Arc<Self>,
        asked: workspaces::WorkspaceFileDiff,
    ) -> Result<FileDiff, ApiError> {
        let workspaces::WorkspaceFileDiff { id, path: file, untracked, from, first_line } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let (path, base_ref) = (worktree.path().to_owned(), worktree.workspace().base_ref.clone());
        // A worker from before `untracked` reads it as absent, so it answers with the tracked entry, as it always has.
        let diff = worker::DiffFile { path, base_ref, file, untracked, from, first_line };
        worktree.link().call_within(READ_ANSWERED_WITHIN, diff).await?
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

    /// A link waits for it to know whether it names a folder, so it's given up on as a file's read is.
    pub(crate) async fn workspace_folder_read(
        self: &Arc<Self>,
        id: WorkspaceId,
        folder: String,
    ) -> Result<WorktreeFiles, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call_within(READ_ANSWERED_WITHIN, worker::FolderRead { path, folder }).await?
    }

    /// A person waits for it with the file in front of them, and a save the worker refused waits for it, so a worker
    /// that doesn't answer is given up on, after as long as the largest file takes to come.
    pub(crate) async fn workspace_file_read(
        self: &Arc<Self>,
        id: WorkspaceId,
        file: protocol::model::FilePath,
    ) -> Result<WorktreeFile, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call_within(READ_ANSWERED_WITHIN, worker::FileRead { path, file }).await?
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

    /// A worker older than this refuses it as unsupported, which the client is told. A person waits for it with the
    /// file in front of them, so a worker that doesn't answer is given up on, and the client is told so, though the
    /// save may still be made.
    pub(crate) async fn workspace_file_patch(
        self: &Arc<Self>,
        asked: files::WorkspaceFilePatch,
    ) -> Result<FilePatched, ApiError> {
        let files::WorkspaceFilePatch { id, path: file, patch: hunks, made_from } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let save = worker::FilePatch { path, file, patch: hunks, made_from };
        worktree.link().call_within(SAVE_ANSWERED_WITHIN, save).await?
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
        worktree.link().call_within(READ_ANSWERED_WITHIN, worker::FileOpenAt { path, commit, file }).await?
    }

    pub(crate) async fn workspace_file_pages(
        self: &Arc<Self>,
        asked: files::WorkspaceFilePages,
    ) -> Result<FilePages, ApiError> {
        let files::WorkspaceFilePages { id, commit, path: file, page_lines, pages } = asked;
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let read = worker::FilePages { path, commit, file, page_lines, pages };
        worktree.link().call_within(READ_ANSWERED_WITHIN, read).await?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use protocol::client::{ApiError, ErrorCode, files, workspaces};
    use protocol::model::{FileContents, FilePatched, TextHash, WorktreeFile};
    use protocol::worker::{FilePatch, WorkerRequest, WorkerResponse};

    use super::super::tests::{hub_with_worktree, serving};
    use crate::worker_link::{READ_ANSWERED_WITHIN, SAVE_ANSWERED_WITHIN, WorkerLink};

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
    async fn a_file_s_read_says_whether_git_ignores_it_as_the_worker_does() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let read = WorktreeFile { contents: FileContents::Text { text: "one\n".into(), version: None }, ignored: true };
        let said = read.clone();
        serving(&hub, &WorkerLink::answering(move |_| Some(Ok(WorkerResponse::FileContents(said.clone())))));

        assert_eq!(hub.workspace_file_read("w".into(), "notes.md".into()).await.unwrap(), read);
    }

    #[tokio::test(start_paused = true)]
    async fn worktree_reads_and_saves_time_out_when_the_worker_never_answers() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        serving(&hub, &WorkerLink::answering(|_| None));
        let diff = workspaces::WorkspaceFileDiff {
            id: "w".into(),
            path: "a.txt".into(),
            untracked: false,
            from: None,
            first_line: 0,
        };
        let pages = files::WorkspaceFilePages {
            id: "w".into(),
            commit: "base".into(),
            path: "a.txt".into(),
            page_lines: 100,
            pages: vec![0],
        };
        let asked_at = tokio::time::Instant::now();

        let patching = hub.workspace_file_patch(asked()).await.unwrap_err();

        assert_eq!(patching.code, ErrorCode::Worker);
        assert_eq!(patching.message, "the worker didn't answer within 30s");
        assert_eq!(asked_at.elapsed(), SAVE_ANSWERED_WITHIN);
        assert_eq!(read_times_out(hub.workspace_file_read("w".into(), "a.txt".into())).await, READ_ANSWERED_WITHIN);
        assert_eq!(read_times_out(hub.workspace_folder_read("w".into(), "docs".into())).await, READ_ANSWERED_WITHIN);
        assert_eq!(read_times_out(hub.workspace_file_diff(diff)).await, READ_ANSWERED_WITHIN);
        assert_eq!(
            read_times_out(hub.workspace_file_open_at("w".into(), "base".into(), "a.txt".into())).await,
            READ_ANSWERED_WITHIN
        );
        assert_eq!(read_times_out(hub.workspace_file_pages(pages)).await, READ_ANSWERED_WITHIN);
    }

    async fn read_times_out<T: std::fmt::Debug>(
        read: impl Future<Output = Result<T, ApiError>>,
    ) -> std::time::Duration {
        let asked_at = tokio::time::Instant::now();

        let error =
            tokio::time::timeout(READ_ANSWERED_WITHIN * 2, read).await.expect("the hub kept waiting").unwrap_err();

        assert_eq!(error.code, ErrorCode::Worker);
        assert_eq!(error.message, "the worker didn't answer within 120s");
        asked_at.elapsed()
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
