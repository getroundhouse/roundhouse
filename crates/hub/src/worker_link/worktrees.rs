use protocol::model::{
    self, Branches, ChangeSummary, ChangedFilesPage, FileContents, FileDiff, FileOpened, FilePatched, FileRange,
    WorktreeFile, WorktreeFiles,
};
use protocol::worker::worktree_reads::WorktreeReadsClient;
use protocol::worker::worktree_writes::WorktreeWritesClient;
use protocol::worker::{
    AttachmentWrite, AttachmentWritten, DiffFile, FileOpenAt, FilePages, FilePatch, FileRead, FileReadAt,
    FileReadRange, FolderRead, GitStatus, ListChangedFiles, ListFiles, ReadBranches, SummarizeChanges, WorktreeThere,
};

use super::worker_calls;

worker_calls!(WorktreeReadsClient {
    WorktreeThere => there -> bool,
    GitStatus => snapshot status -> model::GitStatus,
    ReadBranches => snapshot branches -> Branches,
    SummarizeChanges => snapshot summary -> ChangeSummary,
    ListChangedFiles => snapshot changed_files -> ChangedFilesPage,
    DiffFile => snapshot diff_file -> FileDiff,
    ListFiles => snapshot files -> WorktreeFiles,
    FolderRead => snapshot folder -> WorktreeFiles,
    FileRead => snapshot file -> WorktreeFile,
    FileReadRange => file_range -> FileRange,
    FileReadAt => snapshot file_at -> FileContents,
    FileOpenAt => snapshot open_at -> FileOpened,
    FilePages => snapshot file_pages -> model::FilePages,
});

worker_calls!(WorktreeWritesClient {
    FilePatch => patch -> FilePatched,
    AttachmentWrite => attach -> AttachmentWritten,
});
