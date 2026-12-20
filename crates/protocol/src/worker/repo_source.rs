use serde::{Deserialize, Serialize};

/// It has no `Unknown`, so a worker that doesn't know a kind refuses the request.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoSource {
    /// Whose ignored local files and local settings a new worktree is given.
    Checkout { path: String },
    /// A machine dedicated to one workspace, or an older workspace whose clone stays where it was.
    Clone { url: String },
    /// A distinct kind so an older worker can't silently put two projects' worktrees in the same clone.
    ProjectClone { project_id: crate::model::ProjectId, url: String },
}

impl RepoSource {
    pub fn checkout(&self) -> Option<&str> {
        match self {
            Self::Checkout { path } => Some(path),
            Self::Clone { .. } | Self::ProjectClone { .. } => None,
        }
    }
}
