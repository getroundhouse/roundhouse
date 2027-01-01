use super::held_files::Held;
use crate::attachment::AttachmentBytes;
use crate::model::{self, CommitId, TextHash};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct GitStatus {
    #[n(1)]
    pub path: String,
    /// Only for an archive of a worktree linked to a local checkout.
    #[n(2)]
    pub archive_checkout: Option<String>,
}

/// Git checks both the checkout and ancestry. Either can change before a watch receives its next request.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReviewBase {
    #[n(1)]
    pub branch: model::BranchName,
    #[n(2)]
    pub commits: model::ReviewCommits,
}

impl ReviewBase {
    pub fn of(workspace: &model::Workspace) -> Option<Self> {
        Some(Self {
            commits: workspace.pull_request_linked()?.review.clone()?,
            branch: workspace.pull_request_branch.clone()?,
        })
    }
}

/// Taken against the same base as [`SummarizeChanges`].
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct DiffFile {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub base_ref: Option<String>,
    #[n(3)]
    pub file: String,
    #[n(4)]
    pub untracked: bool,
    #[n(5)]
    pub from: Option<String>,
    #[n(6)]
    pub first_line: u32,
    #[n(7)]
    pub review: Option<ReviewBase>,
}

/// Summarizes a worktree's changes, with no patch.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SummarizeChanges {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub base_ref: Option<String>,
    #[n(3)]
    pub review: Option<ReviewBase>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ListChangedFiles {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub base_ref: Option<String>,
    #[n(3)]
    pub after: model::ChangedFileAt,
    /// The last one seen, from 1, of the files named as `after` is. Names that aren't UTF-8 can read the same once
    /// their bad bytes are replaced.
    #[n(4)]
    pub occurrence: usize,
    #[n(5)]
    pub review: Option<ReviewBase>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ReadBranches {
    #[n(1)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WatchBranches {
    #[n(1)]
    pub path: String,
}

/// Writes into `.context/attachments/`, which git ignores. The same bytes under the same name find the copy already
/// there, and a different file with the same name gets a different name. Nothing has the name until it's whole.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentWrite {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub data: Held<AttachmentBytes>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentWritten {
    #[n(1)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ListFiles {
    #[n(1)]
    pub path: String,
}

/// Refused unless `folder` is a folder inside the worktree once every link is followed.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FolderRead {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub folder: String,
}

/// Reads a file as [`crate::client::files::WorkspaceFileRead`] says.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FileRead {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub file: model::FilePath,
}

/// Refused as [`FolderRead`] is, and when `length` is 0 or more than [`model::MAX_RANGE_BYTES`].
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FileReadRange {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub file: String,
    #[n(3)]
    pub start: u64,
    #[n(4)]
    pub length: u32,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FileReadAt {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub commit: CommitId,
    #[n(3)]
    pub file: String,
}

/// Applies a patch to `file`, as [`crate::client::files::WorkspaceFilePatch`] says, and is refused as it is.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FilePatch {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub file: model::FilePath,
    #[n(3)]
    pub patch: Held<String>,
    #[n(4)]
    pub made_from: TextHash,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FileOpenAt {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub commit: CommitId,
    #[n(3)]
    pub file: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct FilePages {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub commit: CommitId,
    #[n(3)]
    pub file: String,
    #[n(4)]
    pub page_lines: u32,
    #[n(5)]
    pub pages: Vec<u32>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ReadBases {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub query: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub range: crate::comparison::DiffRange,
    /// Only missing endpoints confirmed by the hub as part of this workspace's stack.
    #[n(3)]
    pub fetch: Vec<CommitId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct CompareFile {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub file: crate::comparison::ComparedFile,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct AdvanceBase {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub update: crate::comparison::UpdateBase,
}
