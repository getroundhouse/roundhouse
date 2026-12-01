use serde::{Deserialize, Serialize};

use super::RepoUrl;

/// Never neither, so nothing can take a checkout for granted. A checkout's address is read from its `origin` by a
/// worker on the hub's machine, since the hub runs no git.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoOrigin {
    /// A checkout on the hub's machine, with no address: no worker there has said one yet, or its `origin` has none.
    Checkout { path: String },
    /// *Not built:* adding a repository by its address alone, which `docs/spec/workspaces.md` plans, so nothing makes
    /// one yet.
    Remote { url: RepoUrl },
    /// A checkout on the hub's machine, and the address its `origin` fetched from when a worker there last read it.
    Linked { path: String, url: RepoUrl },
    /// One a newer peer sent, which this build doesn't know. Also what a peer that didn't say reads as.
    #[default]
    #[serde(other)]
    Unknown,
}

impl RepoOrigin {
    pub fn checkout(&self) -> Option<&str> {
        match self {
            Self::Checkout { path } | Self::Linked { path, .. } => Some(path),
            Self::Remote { .. } | Self::Unknown => None,
        }
    }

    pub fn url(&self) -> Option<&RepoUrl> {
        match self {
            Self::Remote { url } | Self::Linked { url, .. } => Some(url),
            Self::Checkout { .. } | Self::Unknown => None,
        }
    }
}
