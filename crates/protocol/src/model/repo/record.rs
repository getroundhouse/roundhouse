use serde::{Deserialize, Serialize};

use super::{Linking, RepoOrigin};
use crate::model::{RepoId, Rev};

/// A repository added to a hub, which the interface calls a project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub id: RepoId,
    pub name: String,
    /// Where it is, with the address it was found by: its checkout's `origin`, as a worker on the hub's machine last
    /// read it. That address is only how the hub finds the link, which says what a machine with no checkout clones.
    #[serde(default)]
    pub origin: RepoOrigin,
    /// Not known from a hub from before links.
    #[serde(default)]
    pub link: Linking,
    pub created_at_ms: i64,
    pub rev: Rev,
}

impl Repo {
    /// The order a hub lists repositories in, and a client shows them: by name, then by ID.
    pub fn by_name(&self, other: &Repo) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}
