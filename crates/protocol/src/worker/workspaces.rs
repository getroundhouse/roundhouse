use serde::{Deserialize, Serialize};

use super::archived::ArchivedGit;
use super::repo_source::RepoSource;
use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::model::{BranchName, Branches};

/// The names a new workspace can't take, since its branches go in a folder of its name: the first part of each local
/// branch's name, and of each of `origin`'s as last fetched, each remote's name, `HEAD` where there's a remote, and
/// each directory where the repository's workspaces go. The hub compares them whatever their case, since git keeps a
/// branch as a file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NamesGitHas {
    pub repo_name: String,
    pub source: RepoSource,
}

impl Request for NamesGitHas {
    type Reply = NamesGitHasReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::NamesGitHas(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NamesGitHasReply {
    pub names: Vec<String>,
}

impl Reply for NamesGitHasReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::NamesGitHas(names) = response else { return Err(response) };
        Ok(names)
    }
}

/// Makes the workspace's worktree from the repository's checkout, or its clone, made first if the worker has none.
/// Fails with `NameTaken` if the worktree's directory exists, or the branch, or a branch git can't have beside it,
/// whatever its case.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PrepareWorkspace {
    pub repo_name: String,
    pub source: RepoSource,
    pub workspace_name: String,
    pub branch: BranchName,
    pub base_ref: Option<String>,
}

impl Request for PrepareWorkspace {
    type Reply = WorkspaceReady;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::PrepareWorkspace(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceReady {
    pub path: String,
    pub branch: BranchName,
    pub base_ref: String,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// `None` when they couldn't be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<Branches>,
}

impl Reply for WorkspaceReady {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::WorkspaceReady(ready) = response else { return Err(response) };
        Ok(ready)
    }
}

/// Makes a workspace's worktree again from its kept branch, in the repository's checkout or its clone. With `archived`,
/// the worker makes the clone and imports the saved bundle and branch refs before making the worktree.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RestoreWorkspace {
    pub source: RepoSource,
    pub path: String,
    pub branch: BranchName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<ArchivedGit>,
}

impl Request for RestoreWorkspace {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::RestoreWorkspace(self)
    }
}

/// Removes the worktree at `path`, a workspace's own or another made for it, and keeps its branch. Fails with
/// `NeedsForce` if that would lose work, unless `force`. Stops watching the branches of another made for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RemoveWorkspace {
    pub source: RepoSource,
    pub path: String,
    pub force: bool,
    /// The workspace's own worktree, when `path` is another made for it, which is then moved aside to be deleted where
    /// the workspace's own would be, since every archive in the repository clears what waits there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
}

impl Request for RemoveWorkspace {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::RemoveWorkspace(self)
    }
}

/// Answered once any [`RemoveWorkspace`] or [`RestoreWorkspace`] still being carried out has ended, so it says where
/// that left the worktree.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorktreeThere {
    pub path: String,
}

impl Request for WorktreeThere {
    type Reply = WorktreeThereReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::WorktreeThere(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorktreeThereReply {
    pub there: bool,
}

impl Reply for WorktreeThereReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::WorktreeThere(there) = response else { return Err(response) };
        Ok(there)
    }
}

/// Resolves when the setup script has finished, however long that is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupWorkspace {
    pub source: RepoSource,
    pub path: String,
    pub env: Vec<(String, String)>,
}

impl Request for SetupWorkspace {
    type Reply = SetupDone;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::SetupWorkspace(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupDone {
    /// `None` if it was stopped.
    pub code: Option<i32>,
}

impl Reply for SetupDone {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::SetupDone(done) = response else { return Err(response) };
        Ok(done)
    }
}

/// Including one asked for just before this that hasn't started yet. Harmless if there isn't one.
#[derive(Clone, Copy, Debug)]
pub struct CancelSetup;

impl Request for CancelSetup {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::CancelSetup
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupLog {
    /// Unread, but sent for a worker of protocol 5, which can't read the request without it, until the next break.
    #[serde(default)]
    pub path: String,
}

impl Request for SetupLog {
    type Reply = SetupLogReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::SetupLog(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SetupLogReply {
    pub text: String,
}

impl Reply for SetupLogReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::SetupLog(log) = response else { return Err(response) };
        Ok(log)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ArchiveScript {
    pub source: RepoSource,
    pub path: String,
    pub env: Vec<(String, String)>,
}

impl Request for ArchiveScript {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::ArchiveScript(self)
    }
}
