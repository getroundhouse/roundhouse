use serde::{Deserialize, Serialize};

use super::{Reply, RepoSource, Request, WorkerRequest, WorkerResponse};
use crate::model::CommitId;

/// Sets the worker's machine up to be kept as a base image, which each new workspace of the repository then starts as
/// a copy of. Makes the repository's clone, and a worktree of its default branch where the worktree of a workspace with
/// its own machine goes, on no branch, and runs the repository's base image script there, with the setup script's log.
/// Resolves when the script has finished, however long that is. The workspace made on a copy takes the worktree over
/// as it's prepared, so what the script built there is the workspace's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BuildBaseImage {
    pub repo_name: String,
    pub source: RepoSource,
    pub env: Vec<(String, String)>,
}

impl Request for BuildBaseImage {
    type Reply = BaseImageBuilt;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::BuildBaseImage(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BaseImageBuilt {
    /// What the script exited with, 0 where the repository names no script, and `None` if a signal ended it.
    pub code: Option<i32>,
    /// What the worktree was made from, such as `origin/main`.
    pub base_ref: String,
    /// The commit the worktree is at.
    pub commit: CommitId,
}

impl Reply for BaseImageBuilt {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::BaseImageBuilt(built) = response else { return Err(response) };
        Ok(built)
    }
}
