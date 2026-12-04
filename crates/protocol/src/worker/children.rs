//! One is removed as the workspace's worktree is, with [`RemoveWorkspace`](super::RemoveWorkspace).

use serde::{Deserialize, Serialize};

use super::repo_source::RepoSource;
use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::model::{BranchName, Branches, CommitId};

/// Copies ignored files into it as setup does, without running the setup script. One there on the branch asked for, or
/// being made there, is made already, so asking again answers with it. Fails with `NameTaken` if something else has the
/// path, or, for a new branch, if the branch exists or git can't have it beside one that does.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AddChildWorktree {
    /// Whose checkout's ignored files are copied in. A clone has none.
    pub source: RepoSource,
    /// Git runs in it, so a base of `HEAD` is the commit it has checked out.
    pub own: String,
    /// In [`CHILDREN`](crate::model::CHILDREN) beside `own`, as `.children/euston/try-the-parser`. A worker refuses one
    /// anywhere else.
    pub path: String,
    pub on: ChildBranch,
}

impl Request for AddChildWorktree {
    type Reply = ChildWorktreeAdded;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AddChildWorktree(self)
    }
}

/// A worker that doesn't know a kind refuses the request, rather than make the worktree some other way.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChildBranch {
    /// `base` is resolved in the workspace's own worktree, so `HEAD` is the commit it has checked out.
    New { branch: BranchName, base: String },
    /// One that exists, as it is.
    Existing { branch: BranchName },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChildWorktreeAdded {
    pub commit: CommitId,
    /// Relative to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copied: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// `None` when they couldn't be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<Branches>,
}

impl Reply for ChildWorktreeAdded {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::ChildWorktreeAdded(added) = response else { return Err(response) };
        Ok(added)
    }
}

/// Watches a child worktree's branches, as [`WatchBranches`](super::WatchBranches) does the workspace's branches, until
/// it's removed through this worker or the worker stops. A later watch of the same worktree replaces it, and the watch
/// of the workspace's worktree stays.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WatchChildBranches {
    pub path: String,
}

impl Request for WatchChildBranches {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::WatchChildBranches(self)
    }
}
