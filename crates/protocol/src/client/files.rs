use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{CommitId, FileContents, FileOpened, FilePages, FileRange, WorkspaceId, WorktreeFiles};

/// Tracked, new and ignored, apart from what's in a folder git ignores whole, or that's a repository of its own, which
/// is listed as a folder for `WorkspaceFolderRead`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFiles {
    pub id: WorkspaceId,
}

impl Request for WorkspaceFiles {
    type Reply = WorktreeFiles;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFiles(self)
    }
}

/// Refused unless it's a folder inside the worktree, links followed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFolderRead {
    pub id: WorkspaceId,
    pub path: String,
}

impl Request for WorkspaceFolderRead {
    type Reply = WorktreeFiles;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFolderRead(self)
    }
}

impl Reply for WorktreeFiles {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::WorktreeFiles(files) = response else { return Err(response) };
        Ok(files)
    }
}

/// `path` is as `WorkspaceFiles` gives it, and refused unless it's a file inside the worktree, links followed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileRead {
    pub id: WorkspaceId,
    pub path: String,
}

impl Request for WorkspaceFileRead {
    type Reply = FileContents;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFileRead(self)
    }
}

/// A link at `path` isn't followed, so it reads as the path it leads to. Refused with `InvalidRequest` when `commit`
/// isn't a full object ID, when `path` isn't written as a list gives it, and when the commit has a folder or a
/// submodule there. Refused with `NotFound` when there's no such commit, or it has nothing at `path`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileReadAt {
    pub id: WorkspaceId,
    pub commit: CommitId,
    pub path: String,
}

impl Request for WorkspaceFileReadAt {
    type Reply = FileContents;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFileReadAt(self)
    }
}

/// Reads part of a workspace's file, for playing a video. Refused as `WorkspaceFileRead` is, and with `InvalidRequest`
/// when `length` is 0 or more than [`crate::model::MAX_RANGE_BYTES`]. A hub whose worker is older than this refuses it
/// as unsupported.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileReadRange {
    pub id: WorkspaceId,
    pub path: String,
    pub start: u64,
    pub length: u32,
}

impl Request for WorkspaceFileReadRange {
    type Reply = FileRange;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFileReadRange(self)
    }
}

impl Reply for FileRange {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FileRange(range) = response else { return Err(response) };
        Ok(range)
    }
}

impl Reply for FileContents {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FileContents(contents) = response else { return Err(response) };
        Ok(contents)
    }
}

/// Opens a file that can be too big for `WorkspaceFileReadAt` to send, to be read with `WorkspaceFilePages`. Answers
/// with every page when the file is small enough, and is refused as `WorkspaceFileReadAt` is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileOpenAt {
    pub id: WorkspaceId,
    pub commit: CommitId,
    pub path: String,
}

impl Request for WorkspaceFileOpenAt {
    type Reply = FileOpened;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFileOpenAt(self)
    }
}

impl Reply for FileOpened {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FileOpened(opened) = response else { return Err(response) };
        Ok(opened)
    }
}

/// Answers with the pages asked for, in the file's order, as many as fit in what's sent at once and always the first,
/// and none past the file's end. A line too long to send whole is cut short, and says so. Refused as
/// `WorkspaceFileReadAt` is, and with `InvalidRequest` when `page_lines` is 0 or more than 4096.
///
/// The request says how many lines a page has, rather than leaving it to the worker, so page `n` is the same lines
/// whichever build of the worker reads it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFilePages {
    pub id: WorkspaceId,
    pub commit: CommitId,
    pub path: String,
    pub page_lines: u32,
    pub pages: Vec<u32>,
}

impl Request for WorkspaceFilePages {
    type Reply = FilePages;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFilePages(self)
    }
}

impl Reply for FilePages {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FilePages(pages) = response else { return Err(response) };
        Ok(pages)
    }
}
