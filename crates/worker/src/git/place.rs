//! Where a workspace's worktree goes under the worker's root for worktrees.

use std::path::{Path, PathBuf};

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::WorktreeFolder;

/// Where a workspace's worktree goes: under `root`, in the folder its hub says.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub root: &'a Path,
    pub repo_name: &'a str,
    pub workspace_name: &'a str,
    pub folder: WorktreeFolder,
}

impl<'a> Place<'a> {
    /// The repository's folder itself, which a base image's worktree takes before any workspace is named.
    pub fn of_repository(root: &'a Path, repo_name: &'a str) -> Self {
        Self { root, repo_name, workspace_name: "", folder: WorktreeFolder::Repository }
    }

    pub(super) fn path(&self) -> PathBuf {
        let repository = self.root.join(self.repo_name);
        match self.folder {
            WorktreeFolder::Workspace => repository.join(self.workspace_name),
            WorktreeFolder::Repository => repository,
        }
    }

    /// Why no worktree is made at `path`, which is there already. Another name's folder can be free, so a folder of
    /// the workspace's name is a name that's taken, which the hub answers with another name. No name frees the
    /// repository's folder.
    pub(super) fn taken(&self, path: &Path) -> ApiError {
        let path = path.display();
        match self.folder {
            WorktreeFolder::Workspace => ApiError::new(ErrorCode::NameTaken, format!("{path} already exists")),
            WorktreeFolder::Repository => {
                let why = format!(
                    "{path} already exists, and it's where the worktree of this machine's one workspace goes, \
                     whatever the workspace is named"
                );
                ApiError::new(ErrorCode::Conflict, why)
            }
        }
    }
}

/// The folder whose directories are the worktrees of a repository's other workspaces, each of which has taken its
/// workspace's name. `None` where the repository's folder is the one worktree, since the directories there are the
/// repository's files.
pub(super) fn beside(root: &Path, repo_name: &str, folder: WorktreeFolder) -> Option<PathBuf> {
    match folder {
        WorktreeFolder::Workspace => Some(root.join(repo_name)),
        WorktreeFolder::Repository => None,
    }
}
