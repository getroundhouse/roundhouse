use std::time::Duration;

use super::archived::{ArchivedGit, CaptureArchive};
use super::held_files::Held;
use super::repo_source::RepoSource;
use crate::client::ApiError;
use crate::model::{BranchName, Branches};

/// For work that takes as long as it takes, such as a script or a clone. Its worker bounds each step that can hang.
/// The hub learns sooner that a worker is lost, as its connection closes.
pub const UNTIL_DONE: Duration = Duration::from_hours(24);

/// A workspace's own worktree and the repository it's in. A call that ends with no answer leaves its outcome unknown,
/// and the work can still be going on. [`WorktreeReads::there`](super::worktree_reads::WorktreeReads::there) waits for
/// it, then says where it left the worktree.
#[rrpc::service]
pub trait Workspaces {
    /// Makes the repository's clone first, if it's one, since a workspace is about to be made.
    #[rpc(timeout = UNTIL_DONE)]
    fn names(request: NamesGitHas) -> Command<Result<NamesGitHasReply, ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn prepare(request: PrepareWorkspace) -> Command<Result<WorkspaceReady, ApiError>>;

    /// Changes nothing, and its bundle can outgrow a frame.
    #[subscription(read_timeout = UNTIL_DONE)]
    fn capture(request: CaptureArchive) -> Snapshot<Result<ArchivedGit, ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn restore(request: RestoreWorkspace) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn remove(request: RemoveWorkspace) -> Command<Result<(), ApiError>>;
}

/// Which folder under the worker's root for worktrees a workspace's worktree is. It has no `Unknown`, so a worker that
/// doesn't know a folder refuses the request.
#[rrpc::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorktreeFolder {
    /// A folder of the workspace's name, in its repository's folder, beside the folders of the repository's other
    /// workspaces.
    #[default]
    #[n(1)]
    Workspace,
    /// Its repository's folder, whatever the workspace is named, for a workspace with its own machine. Every workspace
    /// of a repository then has its worktree at one path, so one workspace can use what another built there.
    #[n(2)]
    Repository,
}

/// The names a new workspace can't take, since its branches go in a folder of its name: the first part of each local
/// branch's name, and of each of `origin`'s as last fetched, each remote's name, and `HEAD` where there's a remote.
/// Where its worktree goes in a folder of its name, the name of each directory beside that folder is taken too. The hub
/// compares the names whatever their case, since git keeps a branch as a file.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct NamesGitHas {
    #[n(1)]
    pub repo_name: String,
    #[n(2)]
    pub source: RepoSource,
    #[n(3)]
    pub folder: WorktreeFolder,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct NamesGitHasReply {
    #[n(1)]
    pub names: Vec<String>,
}

/// Makes the workspace's worktree from the repository's checkout, or its clone, made first if the worker has none.
/// Fails with `NameTaken` if the branch exists, or a branch git can't have beside it, whatever its case. So does a
/// worktree's directory that exists, where the directory has the workspace's name. A repository's folder that exists
/// fails with `Conflict`, since no other name would find that folder free.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct PrepareWorkspace {
    #[n(1)]
    pub repo_name: String,
    #[n(2)]
    pub source: RepoSource,
    #[n(3)]
    pub workspace_name: String,
    #[n(4)]
    pub branch: BranchName,
    #[n(5)]
    pub base_ref: Option<String>,
    #[n(6)]
    pub folder: WorktreeFolder,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceReady {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub branch: BranchName,
    #[n(3)]
    pub base_ref: String,
    #[n(4)]
    pub warnings: Vec<String>,
    /// `None` when they couldn't be read.
    #[n(5)]
    pub branches: Option<Branches>,
}

/// Makes a workspace's worktree again from its kept branch, in the repository's checkout or its clone. With `archived`,
/// the worker makes the clone and imports the saved bundle and branch refs before making the worktree.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct RestoreWorkspace {
    #[n(1)]
    pub source: RepoSource,
    #[n(2)]
    pub path: String,
    #[n(3)]
    pub branch: BranchName,
    #[n(4)]
    pub archived: Option<Held<ArchivedGit>>,
}

/// Removes the worktree at `path`, the workspace's worktree or another made for it, and keeps its branch. Fails with
/// `NeedsForce` if that would lose work, unless `force`. Stops watching the branches of another made for it.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct RemoveWorkspace {
    #[n(1)]
    pub source: RepoSource,
    #[n(2)]
    pub path: String,
    #[n(3)]
    pub force: bool,
    /// The workspace's own worktree, when `path` is another made for it, which is then moved aside to be deleted where
    /// the workspace's worktree would be, since every archive in the repository clears what waits there.
    #[n(4)]
    pub own: Option<String>,
}

/// Answered once any [`RemoveWorkspace`] or [`RestoreWorkspace`] still being carried out has ended, so it says where
/// that left the worktree.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeThere {
    #[n(1)]
    pub path: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveScript {
    /// The project setting on this provider, if overriding the repository's script.
    #[n(1)]
    pub script: Option<String>,
    #[n(2)]
    pub source: RepoSource,
    #[n(3)]
    pub path: String,
    #[n(4)]
    pub env: Vec<(String, String)>,
}
