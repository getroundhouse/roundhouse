use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{
    ClientRequestId, FileDiff, GitDiff, GitStatus, OwnPullRequest, ProjectId, RepositoryId, Workspace, WorkspaceId,
};

/// Generates a name if none is given, and uses the repository's default branch if no base is. Sending the same
/// `client_request_id` again returns the workspace it made, in whatever state it has reached.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceCreate {
    #[serde(rename = "repo_id")]
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<RepositoryId>,
    pub name: Option<String>,
    pub base_ref: Option<String>,
    #[serde(default)]
    pub client_request_id: Option<ClientRequestId>,
}

impl Request for WorkspaceCreate {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceCreate(self)
    }
}

impl Reply for Workspace {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Workspace(workspace) = response else { return Err(response) };
        Ok(workspace)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceList {
    pub include_archived: bool,
}

impl Request for WorkspaceList {
    type Reply = Workspaces;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceList(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Workspaces {
    pub workspaces: Vec<Workspace>,
}

impl Reply for Workspaces {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Workspaces(workspaces) = response else { return Err(response) };
        Ok(workspaces)
    }
}

/// Fails if work would be lost or the archive script fails, unless `force` is set. The branch is kept.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceArchive {
    pub id: WorkspaceId,
    pub force: bool,
}

impl Request for WorkspaceArchive {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceArchive(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRestore {
    pub id: WorkspaceId,
}

impl Request for WorkspaceRestore {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceRestore(self)
    }
}

/// Nothing generated replaces the title typed. It's tidied as [`Title::typed`](crate::model::Title::typed) says, and
/// refused if that leaves nothing or too much.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRename {
    pub id: WorkspaceId,
    pub title: String,
}

impl Request for WorkspaceRename {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceRename(self)
    }
}

/// Titles the workspace from every prompt its chats have had, by a small model, and replies once that has answered.
/// The new title replaces even one typed, but a title set meanwhile stays. Refused as a conflict unless the workspace
/// is ready and a chat has had a prompt with something typed in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRegenerateTitle {
    pub id: WorkspaceId,
}

impl Request for WorkspaceRegenerateTitle {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceRegenerateTitle(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceStatus {
    pub id: WorkspaceId,
}

impl Request for WorkspaceStatus {
    type Reply = GitStatus;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceStatus(self)
    }
}

impl Reply for GitStatus {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GitStatus(status) = response else { return Err(response) };
        Ok(status)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceDiff {
    pub id: WorkspaceId,
}

impl Request for WorkspaceDiff {
    type Reply = GitDiff;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceDiff(self)
    }
}

impl Reply for GitDiff {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GitDiff(diff) = response else { return Err(response) };
        Ok(diff)
    }
}

/// Asks for one file's [`FileDiff`]. Keyed by the file's path and whether it's untracked, since one path can be two
/// entries, as a file taken out of git's index and left in the worktree is, and by where a rename moved it from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceFileDiff {
    pub id: WorkspaceId,
    pub path: String,
    /// Whether to diff the untracked entry. Otherwise it's the tracked one, or the untracked one where git tracks
    /// nothing there, which is how a worker from before this field answers whatever's asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 0, or the `next_line` of the page before.
    #[serde(default)]
    pub first_line: u32,
}

impl Request for WorkspaceFileDiff {
    type Reply = FileDiff;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceFileDiff(self)
    }
}

impl Reply for FileDiff {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::FileDiff(diff) = response else { return Err(response) };
        Ok(diff)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceSetupLog {
    pub id: WorkspaceId,
}

impl Request for WorkspaceSetupLog {
    type Reply = SetupLog;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceSetupLog(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupLog {
    pub text: String,
}

impl Reply for SetupLog {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::SetupLog(log) = response else { return Err(response) };
        Ok(log)
    }
}

/// Copies local files and runs the setup script again. Refused while setup is running.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceRerunSetup {
    pub id: WorkspaceId,
}

impl Request for WorkspaceRerunSetup {
    type Reply = Workspace;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspaceRerunSetup(self)
    }
}

/// Reads it now, and every client hears of it. `None` if there isn't one, or if it can't be read here and none was
/// known. When it can't be read just now, as while GitHub can't be reached, the reply is what was known, and an error
/// if nothing was.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspacePullRequest {
    pub id: WorkspaceId,
}

impl Request for WorkspacePullRequest {
    type Reply = PullRequestReply;

    fn into_request(self) -> ClientRequest {
        ClientRequest::WorkspacePullRequest(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PullRequestReply {
    pub pull_request: Option<OwnPullRequest>,
}

impl Reply for PullRequestReply {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::PullRequest(found) = response else { return Err(response) };
        Ok(found)
    }
}
