use super::RepoSource;
use super::workspaces::UNTIL_DONE;
use crate::client::ApiError;
use crate::model::CommitId;

/// Sets a machine up to be kept as a base image, which each new workspace of the project then starts as a copy of. A
/// build that loses its worker is thrown away with its machine.
#[rrpc::service]
pub trait BaseImages {
    /// Makes the repository's clone, and a worktree of its default branch where the worktree of a workspace with its
    /// own machine goes, on no branch. The workspace made on a copy takes the worktree over as it's prepared, so what
    /// the image script built there is the workspace's.
    #[rpc(timeout = UNTIL_DONE)]
    fn prepare(request: PrepareBaseImage) -> Command<Result<BaseImagePrepared, ApiError>>;

    /// Sent once, after the last worktree is ready. Runs in the folder that holds them, with setup's log.
    #[rpc(timeout = UNTIL_DONE)]
    fn run_script(request: RunImageScript) -> Command<Result<ImageScriptEnded, ApiError>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareBaseImage {
    #[n(1)]
    pub repo_name: String,
    #[n(2)]
    pub source: RepoSource,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseImagePrepared {
    /// The commit the worktree is at.
    #[n(1)]
    pub commit: CommitId,
    #[n(2)]
    pub warnings: Vec<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunImageScript {
    #[n(1)]
    pub script: String,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageScriptEnded {
    /// `None` if a signal ended it.
    #[n(1)]
    pub code: Option<i32>,
}
