use std::future::ready;
use std::path::Path;

use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::{BaseChoices, Compared};
use protocol::model::{self, ByteRange, FilePath};
use protocol::worker::worktree_reads::WorktreeReads;
use protocol::worker::{
    Compare, CompareFile, DiffFile, FileOpenAt, FilePages, FileRead, FileReadAt, FileReadRange, FolderRead, GitStatus,
    ListChangedFiles, ListFiles, ReadBases, ReadBranches, SummarizeChanges, WorktreeThere,
};
use rrpc::{Context, Feed, HandlerResult, Message, Result};

use super::super::worktrees;
use super::service::Service;
use crate::{files, git};

pub(super) type Read<T> = Feed<std::result::Result<T, ApiError>, ()>;
type Answer<T> = std::result::Result<T, ApiError>;

/// Read once the hub knows the worker has the request, since git can take longer than the hub waits for that.
pub(super) fn read<T>(read: impl Future<Output = Answer<T>> + Send + 'static) -> impl Future<Output = Result<Read<T>>>
where
    Answer<T>: Message,
{
    ready(Ok(Feed::deferred(async move { Ok((read.await, 0)) })))
}

/// A read of the disk goes on in its thread if the hub stops waiting for it.
pub(super) async fn off_thread<T: Send + 'static>(
    doing: &str,
    read: impl FnOnce() -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("{doing} stopped: {e}")))?
}

impl WorktreeReads for Service {
    async fn there(&self, cx: Context, request: WorktreeThere) -> HandlerResult<Answer<bool>> {
        cx.reply(worktrees::there(&self.state, request).await)
    }

    fn bases(&self, _: Context, request: ReadBases) -> impl Future<Output = Result<Read<BaseChoices>>> {
        let given = self.state.given();
        read(async move { git::bases::choices(&given, Path::new(&request.path), &request.query).await })
    }

    fn compare(&self, _: Context, request: Compare) -> impl Future<Output = Result<Read<Compared>>> {
        let given = self.state.given();
        read(async move {
            git::comparison::summarize(&given, Path::new(&request.path), &request.range, &request.fetch).await
        })
    }

    fn compared_file(&self, _: Context, request: CompareFile) -> impl Future<Output = Result<Read<model::FileDiff>>> {
        let given = self.state.given();
        read(async move { git::comparison::file(&given, Path::new(&request.path), &request.file).await })
    }

    fn status(&self, _cx: Context, request: GitStatus) -> impl Future<Output = Result<Read<model::GitStatus>>> {
        let given = self.state.given();
        let GitStatus { path, archive_checkout } = request;
        read(async move {
            match archive_checkout {
                Some(checkout) => git::archive_status(&given, Path::new(&checkout), &path).await,
                None => git::status(&given, &path).await,
            }
        })
    }

    fn branches(&self, _cx: Context, request: ReadBranches) -> impl Future<Output = Result<Read<model::Branches>>> {
        let given = self.state.given();
        read(async move { git::branches::read_now(&given, Path::new(&request.path)).await })
    }

    fn summary(
        &self,
        _cx: Context,
        request: SummarizeChanges,
    ) -> impl Future<Output = Result<Read<model::ChangeSummary>>> {
        let (given, changes) = (self.state.given(), self.state.changes.clone());
        read(async move {
            changes
                .summarize(&given, Path::new(&request.path), request.base_ref.as_deref(), request.review.as_ref())
                .await
        })
    }

    fn changed_files(
        &self,
        _cx: Context,
        request: ListChangedFiles,
    ) -> impl Future<Output = Result<Read<model::ChangedFilesPage>>> {
        let (given, changes) = (self.state.given(), self.state.changes.clone());
        read(async move { changes.page(&given, &request).await })
    }

    fn diff_file(&self, _cx: Context, request: DiffFile) -> impl Future<Output = Result<Read<model::FileDiff>>> {
        let given = self.state.given();
        read(async move { git::diff_file(&given, &request).await })
    }

    fn files(&self, _cx: Context, request: ListFiles) -> impl Future<Output = Result<Read<model::WorktreeFiles>>> {
        let given = self.state.given();
        read(async move { files::list(&given, Path::new(&request.path)).await })
    }

    fn folder(&self, _cx: Context, request: FolderRead) -> impl Future<Output = Result<Read<model::WorktreeFiles>>> {
        let FolderRead { path, folder } = request;
        read(off_thread("reading a folder", move || files::read_folder(Path::new(&path), &folder)))
    }

    fn file(&self, _cx: Context, request: FileRead) -> impl Future<Output = Result<Read<model::WorktreeFile>>> {
        let given = self.state.given();
        let FileRead { path, file } = request;
        read(async move {
            let worktree = Path::new(&path);
            match file {
                FilePath::Worktree(file) => files::worktree_file(&given, worktree, &file).await,
                FilePath::Outside { .. } => Ok(files::read(worktree, file).await?.into()),
            }
        })
    }

    async fn file_range(&self, cx: Context, request: FileReadRange) -> HandlerResult<Answer<model::FileRange>> {
        let FileReadRange { path, file, start, length } = request;
        let part = move || files::read_range(Path::new(&path), &file, ByteRange::new(start, length)?);
        cx.reply(off_thread("reading part of a file", part).await)
    }

    fn file_at(&self, _cx: Context, request: FileReadAt) -> impl Future<Output = Result<Read<model::FileContents>>> {
        let given = self.state.given();
        let FileReadAt { path, commit, file } = request;
        read(async move { files::read_at(&given, Path::new(&path), &commit, &file).await })
    }

    fn open_at(&self, _cx: Context, request: FileOpenAt) -> impl Future<Output = Result<Read<model::FileOpened>>> {
        let given = self.state.given();
        let FileOpenAt { path, commit, file } = request;
        read(async move { files::open_at(&given, Path::new(&path), &commit, &file).await })
    }

    fn file_pages(&self, _cx: Context, request: FilePages) -> impl Future<Output = Result<Read<model::FilePages>>> {
        let given = self.state.given();
        let FilePages { path, commit, file, page_lines, pages } = request;
        read(async move { files::pages(&given, Path::new(&path), &commit, &file, page_lines, &pages).await })
    }
}
