use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Linking, ProjectId, RepoOrigin, RepositoryId, Rev, ToolServerId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Project {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at_ms: Option<i64>,
    pub id: ProjectId,
    pub name: String,
    /// Clients and hubs that read only project records see the first repository here.
    #[serde(default)]
    pub origin: RepoOrigin,
    /// The first repository’s link for the same clients.
    #[serde(default)]
    pub link: Linking,
    pub created_at_ms: i64,
    /// None follows the hub default. A disconnected account stays selected until the person replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_account: Option<super::GithubAccountId>,
    /// The hub's tool servers its agents have, which a person manages on the project. None from a hub from before
    /// projects listed theirs, where every project's agents have every server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_servers: Option<BTreeSet<ToolServerId>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub machines: std::collections::BTreeMap<super::ProviderName, super::MachineSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<super::ImageBuild>,
    // Goes at client protocol 7. Make this field required once every hub sends even an empty pair of scripts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_scripts: Option<super::WorkspaceScripts>,
    pub rev: Rev,
}

impl Project {
    pub fn preferred_provider(&self) -> Option<&super::ProviderName> {
        self.machines.iter().find_map(|(name, machine)| machine.preferred.then_some(name))
    }

    /// Whether its agents have the hub's tool server `id`.
    pub fn has_tool_server(&self, id: &ToolServerId) -> bool {
        self.tool_servers.as_ref().is_none_or(|theirs| theirs.contains(id))
    }

    pub fn by_name(&self, other: &Project) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}

/// One of a project's repositories. Two projects using the same checkout each have their own record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detached: bool,
    pub id: RepositoryId,
    pub project_id: ProjectId,
    /// The folder name for future worktrees, unique within the project.
    pub name: String,
    /// The original name when another repository in the project shares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub origin: RepoOrigin,
    pub link: Linking,
    pub rev: Rev,
}

/// Those of `choices` that `query` names, as a person or an agent types one, by the ID and the name `fields` gives: a
/// full ID wins over a name, and a name wins over an abbreviated ID, so ties need a longer ID.
pub fn by_id_or_name<'a, T>(
    choices: impl Iterator<Item = &'a T> + Clone,
    query: &str,
    fields: impl Fn(&T) -> (&str, &str),
) -> Vec<&'a T> {
    let exact = choices.clone().filter(|item| fields(item).0 == query).collect::<Vec<_>>();
    if !exact.is_empty() {
        return exact;
    }
    let named = choices.clone().filter(|item| fields(item).1 == query).collect::<Vec<_>>();
    if !named.is_empty() {
        return named;
    }
    choices.filter(|item| fields(item).0.starts_with(query)).collect()
}
