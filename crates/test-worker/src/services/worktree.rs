use std::future::ready;

use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::{BaseChoices, Compared};
use protocol::model::{
    self, Branches, ChangeSummary, ChangedFilesPage, FileContents, FileDiff, FileOpened, FilePatched, FileRange,
    WorktreeFile, WorktreeFiles,
};
use protocol::worker::worktree_reads::WorktreeReads;
use protocol::worker::worktree_watches::WorktreeWatches;
use protocol::worker::worktree_writes::WorktreeWrites;
use protocol::worker::{
    AdvanceBase, AttachmentWrite, AttachmentWritten, Compare, CompareFile, DiffFile, FileOpenAt, FilePages, FilePatch,
    FileRead, FileReadAt, FileReadRange, FolderRead, GitStatus, ListChangedFiles, ListFiles, ReadBases, ReadBranches,
    SummarizeChanges, WatchBranches, WorktreeThere,
};
use rrpc::{Context, Feed, HandlerResult, Message};

use crate::calls::{Call, calls};
use crate::handle::WorkerState;
use crate::serve::Serves;

calls! {
    AdvanceBase => (),
    ReadBases => BaseChoices,
    Compare => Compared,
    CompareFile => FileDiff,
    WorktreeThere => bool,
    GitStatus => model::GitStatus,
    ReadBranches => Branches,
    SummarizeChanges => ChangeSummary,
    ListChangedFiles => ChangedFilesPage,
    DiffFile => FileDiff,
    ListFiles => WorktreeFiles,
    FolderRead => WorktreeFiles,
    FileRead => WorktreeFile,
    FileReadRange => FileRange,
    FileReadAt => FileContents,
    FileOpenAt => FileOpened,
    FilePages => model::FilePages,
    FilePatch => FilePatched,
    AttachmentWrite => AttachmentWritten,
}

pub(super) type Read<T> = rrpc::Result<Feed<Result<T, ApiError>, ()>>;

impl Serves {
    /// Reads that can outgrow a frame. A test can hold the answer for longer than a read may take to open.
    pub(super) fn read<R: Call<Reply: Message>>(
        &self,
        request: R,
        own: impl FnOnce(&mut WorkerState, R) -> Result<R::Reply, ApiError> + Send + 'static,
    ) -> impl Future<Output = Read<R::Reply>> {
        let worker = self.worker.clone();
        ready(Ok(Feed::deferred(async move { Ok((worker.answer(request, own).await, 0)) })))
    }
}

impl WorktreeReads for Serves {
    async fn there(&self, cx: Context, request: WorktreeThere) -> HandlerResult<Result<bool, ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(true)).await)
    }

    fn bases(&self, _: Context, request: ReadBases) -> impl Future<Output = Read<BaseChoices>> {
        self.read(request, |_, _| Ok(BaseChoices::default()))
    }

    fn compare(&self, _: Context, request: Compare) -> impl Future<Output = Read<Compared>> {
        self.read(request, |worker, request| {
            Ok(Compared { summary: worker.files.summarize_changes(), tip: request.range.tip })
        })
    }

    fn compared_file(&self, _: Context, request: CompareFile) -> impl Future<Output = Read<FileDiff>> {
        self.read(request, |worker, request| {
            let diff = request.file;
            worker.files.diff_file(diff.file, diff.untracked, diff.first_line)
        })
    }

    fn status(&self, _: Context, request: GitStatus) -> impl Future<Output = Read<model::GitStatus>> {
        self.read(request, |_, _| Ok(model::GitStatus::default()))
    }

    fn branches(&self, _: Context, request: ReadBranches) -> impl Future<Output = Read<Branches>> {
        self.read(request, |worker, _| {
            worker.branches.get().ok_or_else(|| ApiError::new(ErrorCode::Worker, "the test gave no branches"))
        })
    }

    fn summary(&self, _: Context, request: SummarizeChanges) -> impl Future<Output = Read<ChangeSummary>> {
        self.read(request, |worker, _| Ok(worker.files.summarize_changes()))
    }

    fn changed_files(&self, _: Context, request: ListChangedFiles) -> impl Future<Output = Read<ChangedFilesPage>> {
        self.read(request, |worker, _| {
            let base_commit = worker.files.summarize_changes().base_commit;
            Ok(ChangedFilesPage { base_commit, files: Vec::new(), left_out: 0 })
        })
    }

    fn diff_file(&self, _: Context, request: DiffFile) -> impl Future<Output = Read<FileDiff>> {
        self.read(request, |worker, diff| worker.files.diff_file(diff.file, diff.untracked, diff.first_line))
    }

    fn files(&self, _: Context, request: ListFiles) -> impl Future<Output = Read<WorktreeFiles>> {
        self.read(request, |worker, _| Ok(worker.files.worktree.clone()))
    }

    fn folder(&self, _: Context, request: FolderRead) -> impl Future<Output = Read<WorktreeFiles>> {
        self.read(request, |worker, read| worker.files.folder_read(&read.folder))
    }

    fn file(&self, _: Context, request: FileRead) -> impl Future<Output = Read<WorktreeFile>> {
        self.read(request, |worker, read| worker.files.file_read(read.file.as_str()))
    }

    async fn file_range(&self, cx: Context, request: FileReadRange) -> HandlerResult<Result<FileRange, ApiError>> {
        let read = |worker: &mut WorkerState, read: FileReadRange| {
            worker.files.file_read_range(&read.file, read.start, read.length)
        };
        cx.reply(self.worker.answer(request, read).await)
    }

    fn file_at(&self, _: Context, request: FileReadAt) -> impl Future<Output = Read<FileContents>> {
        self.read(request, |worker, read| worker.files.file_read_at(&read.file))
    }

    fn open_at(&self, _: Context, request: FileOpenAt) -> impl Future<Output = Read<FileOpened>> {
        self.read(request, |worker, open| worker.files.file_open_at(&open.file))
    }

    fn file_pages(&self, _: Context, request: FilePages) -> impl Future<Output = Read<model::FilePages>> {
        self.read(request, |worker, read| worker.files.file_pages(&read.file, read.page_lines, &read.pages))
    }
}

impl WorktreeWrites for Serves {
    async fn update_base(&self, cx: Context, request: AdvanceBase) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }

    async fn patch(&self, cx: Context, request: FilePatch) -> HandlerResult<Result<FilePatched, ApiError>> {
        let patch = match self.fetch(&request.patch).await {
            Ok(patch) => patch,
            Err(error) => return cx.reply(Err(error)),
        };
        self.worker.state.lock().patches.push(patch.clone());
        let write = |worker: &mut WorkerState, write: FilePatch| {
            worker.files.file_patch(write.file.as_str(), &patch, &write.made_from)
        };
        cx.reply(self.worker.answer(request, write).await)
    }

    async fn attach(
        &self,
        cx: Context,
        request: AttachmentWrite,
    ) -> HandlerResult<Result<AttachmentWritten, ApiError>> {
        let data = match self.fetch(&request.data).await {
            Ok(data) => data,
            Err(error) => return cx.reply(Err(error)),
        };
        let write = |worker: &mut WorkerState, write: AttachmentWrite| {
            let path = format!("{}/.context/attachments/{}", write.path, write.name);
            if let Some(agents) = &worker.scripted {
                agents.placed(path.clone(), data.into_vec());
            }
            Ok(AttachmentWritten { path })
        };
        cx.reply(self.worker.answer(request, write).await)
    }
}

impl WorktreeWatches for Serves {
    fn changes(
        &self,
        _: Context,
        _: SummarizeChanges,
    ) -> impl Future<Output = rrpc::Result<Feed<Option<ChangeSummary>, Option<ChangeSummary>>>> {
        ready(Ok(self.worker.state.lock().changes.feed()))
    }

    fn branches(
        &self,
        _: Context,
        _: WatchBranches,
    ) -> impl Future<Output = rrpc::Result<Feed<Option<Branches>, Option<Branches>>>> {
        ready(Ok(self.worker.state.lock().branches.feed()))
    }
}
