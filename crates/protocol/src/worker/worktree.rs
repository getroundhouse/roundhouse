use serde::{Deserialize, Serialize};

use crate::attachment::AttachmentBytes;
use crate::model::{self, CommitId, TextHash};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GitStatus {
    pub path: String,
    /// Only for an archive of a worktree linked to a local checkout. An older worker still checks with Git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_checkout: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GitDiff {
    pub path: String,
    pub base_ref: Option<String>,
}

/// Taken against the same base as [`SummarizeChanges`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiffFile {
    pub path: String,
    pub base_ref: Option<String>,
    pub file: String,
    /// An older worker answers with the tracked entry, or the untracked one where git tracks nothing at `file`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    pub from: Option<String>,
    pub first_line: u32,
}

/// Summarizes a worktree's changes, with no patch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SummarizeChanges {
    pub path: String,
    pub base_ref: Option<String>,
}

/// The worker sends a [`super::WorkerFrame::Changes`] at once, and again whenever the summary differs from the last:
/// once the files have been still for 100 ms or changing for a second, and every few minutes regardless. The watch ends
/// when the hub that asked disconnects, and a later watch of the same path replaces it. The first frame is read once
/// the OS's watch has started, so it covers what changed before.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WatchChanges {
    pub path: String,
    pub base_ref: Option<String>,
    pub watching: bool,
    /// A worker can send a missing summary on a failed read only when this hub can take it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub report_failures: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListChangedFilesAt {
    pub page: ListChangedFiles,
    /// One-based within equal names after replacement of invalid UTF-8 bytes.
    pub occurrence: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListChangedFiles {
    pub path: String,
    pub base_ref: Option<String>,
    pub after: model::ChangedFileAt,
}

/// Sends a [`super::WorkerFrame::Branches`] at once, and again each time they change, until the worker stops. A later
/// watch replaces it. Replies once it has sent that first frame, or found it can't read the branches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WatchBranches {
    pub path: String,
}

/// Writes into `.context/attachments/`, which git ignores. The same bytes under the same name find the copy already
/// there, and a different file with the same name gets a different name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentWrite {
    pub path: String,
    pub name: String,
    pub data: AttachmentBytes,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentWritten {
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListFiles {
    pub path: String,
}

/// Refused unless `folder` stays inside the worktree or, through its managed `.context/tmp` link, inside the
/// workspace's temporary folder once every link is followed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FolderRead {
    pub path: String,
    pub folder: String,
}

/// Reads a file as [`crate::client::files::WorkspaceFileRead`] says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileRead {
    pub path: String,
    pub file: model::FilePath,
}

/// Refused as [`FolderRead`] is, and when `length` is 0 or more than [`model::MAX_RANGE_BYTES`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileReadRange {
    pub path: String,
    pub file: String,
    pub start: u64,
    pub length: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileReadAt {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
}

/// Applies a patch to `file`, as [`crate::client::files::WorkspaceFilePatch`] says, and is refused as it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FilePatch {
    pub path: String,
    pub file: model::FilePath,
    pub patch: String,
    pub made_from: TextHash,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileOpenAt {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FilePages {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
    pub page_lines: u32,
    pub pages: Vec<u32>,
}
