use serde::{Deserialize, Serialize};

use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::attachment::AttachmentBytes;
use crate::model::{self, CommitId, FileContents, FileOpened, FilePatched, TextHash, WorktreeFiles};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GitStatus {
    pub path: String,
}

impl Request for GitStatus {
    type Reply = model::GitStatus;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::GitStatus(self)
    }
}

impl Reply for model::GitStatus {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::GitStatus(status) = response else { return Err(response) };
        Ok(status)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GitDiff {
    pub path: String,
    pub base_ref: Option<String>,
}

impl Request for GitDiff {
    type Reply = model::GitDiff;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::GitDiff(self)
    }
}

impl Reply for model::GitDiff {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::GitDiff(diff) = response else { return Err(response) };
        Ok(diff)
    }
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

impl Request for DiffFile {
    type Reply = model::FileDiff;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::DiffFile(self)
    }
}

impl Reply for model::FileDiff {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FileDiff(diff) = response else { return Err(response) };
        Ok(diff)
    }
}

/// Summarizes a worktree's changes, with no patch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SummarizeChanges {
    pub path: String,
    pub base_ref: Option<String>,
}

impl Request for SummarizeChanges {
    type Reply = model::ChangeSummary;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::SummarizeChanges(self)
    }
}

impl Reply for model::ChangeSummary {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::ChangeSummary(summary) = response else { return Err(response) };
        Ok(summary)
    }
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
}

impl Request for WatchChanges {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::WatchChanges(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListChangedFiles {
    pub path: String,
    pub base_ref: Option<String>,
    pub after: model::ChangedFileAt,
}

impl Request for ListChangedFiles {
    type Reply = model::ChangedFilesPage;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::ListChangedFiles(self)
    }
}

impl Reply for model::ChangedFilesPage {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::ChangedFilesPage(page) = response else { return Err(response) };
        Ok(page)
    }
}

/// Sends a [`super::WorkerFrame::Branches`] at once, and again each time they change, until the worker stops. A later
/// watch replaces it. Replies once it has sent that first frame, or found it can't read the branches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WatchBranches {
    pub path: String,
}

impl Request for WatchBranches {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::WatchBranches(self)
    }
}

/// Writes into `.context/attachments/`, which git ignores. The same bytes under the same name find the copy already
/// there, and a different file with the same name gets a different name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentWrite {
    pub path: String,
    pub name: String,
    pub data: AttachmentBytes,
}

impl Request for AttachmentWrite {
    type Reply = AttachmentWritten;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AttachmentWrite(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AttachmentWritten {
    pub path: String,
}

impl Reply for AttachmentWritten {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::AttachmentWritten(written) = response else { return Err(response) };
        Ok(written)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ListFiles {
    pub path: String,
}

impl Request for ListFiles {
    type Reply = WorktreeFiles;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::ListFiles(self)
    }
}

/// Refused unless `folder` is a folder inside the worktree once every link is followed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FolderRead {
    pub path: String,
    pub folder: String,
}

impl Request for FolderRead {
    type Reply = WorktreeFiles;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FolderRead(self)
    }
}

impl Reply for WorktreeFiles {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::Files(files) = response else { return Err(response) };
        Ok(files)
    }
}

/// Refused unless `file` is a file inside the worktree once every link is followed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileRead {
    pub path: String,
    pub file: String,
}

impl Request for FileRead {
    type Reply = FileContents;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FileRead(self)
    }
}

/// Refused as [`FileRead`] is, and when `length` is 0 or more than [`model::MAX_RANGE_BYTES`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileReadRange {
    pub path: String,
    pub file: String,
    pub start: u64,
    pub length: u32,
}

impl Request for FileReadRange {
    type Reply = model::FileRange;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FileReadRange(self)
    }
}

impl Reply for model::FileRange {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FileRange(range) = response else { return Err(response) };
        Ok(range)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileReadAt {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
}

impl Request for FileReadAt {
    type Reply = FileContents;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FileReadAt(self)
    }
}

impl Reply for FileContents {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FileContents(contents) = response else { return Err(response) };
        Ok(contents)
    }
}

/// Applies a patch to `file`, as [`crate::client::files::WorkspaceFilePatch`] says, and is refused as it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FilePatch {
    pub path: String,
    pub file: String,
    pub patch: String,
    pub made_from: TextHash,
}

impl Request for FilePatch {
    type Reply = FilePatched;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FilePatch(self)
    }
}

impl Reply for FilePatched {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FilePatched(patched) = response else { return Err(response) };
        Ok(patched)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileOpenAt {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
}

impl Request for FileOpenAt {
    type Reply = FileOpened;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FileOpenAt(self)
    }
}

impl Reply for FileOpened {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FileOpened(opened) = response else { return Err(response) };
        Ok(opened)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FilePages {
    pub path: String,
    pub commit: CommitId,
    pub file: String,
    pub page_lines: u32,
    pub pages: Vec<u32>,
}

impl Request for FilePages {
    type Reply = model::FilePages;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::FilePages(self)
    }
}

impl Reply for model::FilePages {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::FilePages(pages) = response else { return Err(response) };
        Ok(pages)
    }
}
