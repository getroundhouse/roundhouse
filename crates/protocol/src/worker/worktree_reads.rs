//! What a worktree holds. A reply that can outgrow one frame comes in pages.

use std::time::Duration;

use super::{
    Compare, CompareFile, DiffFile, FileOpenAt, FilePages, FileRead, FileReadAt, FileReadRange, FolderRead, GitStatus,
    ListChangedFiles, ListFiles, ReadBases, ReadBranches, SummarizeChanges, WorktreeThere,
};
use crate::client::ApiError;
use crate::comparison::{BaseChoices, Compared};
use crate::model;

/// An image of up to 64 MiB takes about 90 s at 6 Mbit/s, so this lets the largest come over a link that fast.
pub const READ_WITHIN: Duration = Duration::from_mins(2);

#[rrpc::service]
pub trait WorktreeReads {
    /// Whether `path` is the top of a worktree, once any removal or restore of it has ended. An error says nothing of
    /// whether it's there.
    #[rpc(timeout = READ_WITHIN)]
    fn there(request: WorktreeThere) -> Query<Result<bool, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn bases(request: ReadBases) -> Snapshot<Result<BaseChoices, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn compare(request: Compare) -> Snapshot<Result<Compared, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn compared_file(request: CompareFile) -> Snapshot<Result<model::FileDiff, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn status(request: GitStatus) -> Snapshot<Result<model::GitStatus, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn branches(request: ReadBranches) -> Snapshot<Result<model::Branches, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn summary(request: SummarizeChanges) -> Snapshot<Result<model::ChangeSummary, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn changed_files(request: ListChangedFiles) -> Snapshot<Result<model::ChangedFilesPage, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn diff_file(request: DiffFile) -> Snapshot<Result<model::FileDiff, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn files(request: ListFiles) -> Snapshot<Result<model::WorktreeFiles, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn folder(request: FolderRead) -> Snapshot<Result<model::WorktreeFiles, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn file(request: FileRead) -> Snapshot<Result<model::WorktreeFile, ApiError>>;

    /// [`model::MAX_RANGE_BYTES`] keeps it within a frame.
    #[rpc(timeout = READ_WITHIN)]
    fn file_range(request: FileReadRange) -> Query<Result<model::FileRange, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn file_at(request: FileReadAt) -> Snapshot<Result<model::FileContents, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn open_at(request: FileOpenAt) -> Snapshot<Result<model::FileOpened, ApiError>>;

    #[subscription(read_timeout = READ_WITHIN)]
    fn file_pages(request: FilePages) -> Snapshot<Result<model::FilePages, ApiError>>;
}
