use serde::{Deserialize, Serialize};

/// It has no `Unknown`, so a worker that doesn't know a kind refuses the request.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoSource {
    /// Whose ignored local files and local settings a new worktree is given.
    Checkout { path: String },
    /// Cloned the first time a workspace needs it, into a clone the machine's workers share, and fetched from then on.
    Clone { url: String },
}

impl RepoSource {
    pub fn checkout(&self) -> Option<&str> {
        match self {
            Self::Checkout { path } => Some(path),
            Self::Clone { .. } => None,
        }
    }
}
