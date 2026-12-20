use serde::{Deserialize, Serialize};

use super::RepoSource;
use crate::model::CommitId;

/// Sets the worker's machine up to be kept as a base image, which each new workspace of the project then starts as a
/// copy of. Makes the repository's clone, and a worktree of its default branch where the worktree of a workspace with
/// its own machine goes, on no branch, and runs `script` there, with the setup script's log. Resolves when the script
/// has finished, however long that is. The workspace made on a copy takes the worktree over as it's prepared, so what
/// the script built there is the workspace's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PrepareBaseImage {
    pub repo_name: String,
    pub source: RepoSource,
    /// What the hub keeps for the project on this machine's provider, as shell. `None` where it keeps none, and the
    /// clone and the worktree are made all the same.
    pub script: Option<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BaseImagePrepared {
    /// What the script exited with, 0 where the hub sent none, and `None` if a signal ended it.
    pub code: Option<i32>,
    /// What the worktree was made from, such as `origin/main`.
    pub base_ref: String,
    /// The commit the worktree is at.
    pub commit: CommitId,
    /// Kept in the image output after another repository or the image script replaces the worker's setup log.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Sent once after the last worktree is ready. An old worker must reject it instead of silently
/// running a project script in the directory of a single repository.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RunImageScript {
    pub script: String,
}
