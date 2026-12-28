use serde::{Deserialize, Serialize};

/// It has no `Unknown`, so a worker that doesn't know a kind refuses the request.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoSource {
    /// Whose ignored local files and local settings a new worktree is given.
    #[n(1)]
    Checkout {
        #[n(1)]
        path: String,
    },
    /// A machine dedicated to one workspace, or an older workspace whose clone stays where it was.
    #[n(2)]
    Clone {
        #[n(1)]
        url: String,
    },
    /// A distinct kind so an older worker can't silently put two projects' worktrees in the same clone.
    #[n(3)]
    ProjectClone {
        #[n(1)]
        project_id: crate::model::ProjectId,
        #[n(2)]
        url: String,
    },
}

impl RepoSource {
    pub fn checkout(&self) -> Option<&str> {
        match self {
            Self::Checkout { path } => Some(path),
            Self::Clone { .. } | Self::ProjectClone { .. } => None,
        }
    }
}
