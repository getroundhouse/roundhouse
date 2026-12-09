use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Linking, RepoOrigin};
use crate::model::{RepoId, Rev, ToolServerId};

/// A repository added to a hub, which the interface calls a project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub id: RepoId,
    pub name: String,
    /// The address is only how the hub finds the link, which says what a machine with no checkout clones.
    #[serde(default)]
    pub origin: RepoOrigin,
    /// Not known from a hub from before links.
    #[serde(default)]
    pub link: Linking,
    pub created_at_ms: i64,
    /// The hub's tool servers its agents have, which a person manages on the project. None from a hub from before
    /// projects listed theirs, where every project's agents have every server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_servers: Option<BTreeSet<ToolServerId>>,
    pub rev: Rev,
}

impl Repo {
    /// Whether its agents have the hub's tool server `id`.
    pub fn has_tool_server(&self, id: &ToolServerId) -> bool {
        self.tool_servers.as_ref().is_none_or(|theirs| theirs.contains(id))
    }

    pub fn by_name(&self, other: &Repo) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}
