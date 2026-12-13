use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, ProjectId, ProviderName, RepositoryId, Rev};

/// Each part can change what an agent offers. A chat's list and the new-workspace dialog's are one when they share a
/// key, so the hub asks the agent once for both.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModelListKey {
    pub agent: AgentKind,
    #[serde(rename = "repo")]
    pub project: ProjectId,
    /// The checkout can change the models an agent offers. Absent for catalogs kept before the project split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryId>,
    /// Two providers that run the same version of the CLI have a list each, so a chat on one is never offered what the
    /// CLI offers as the other configures it.
    pub provider: ProviderName,
    /// `None` for the login the machine has itself.
    pub account: Option<AccountId>,
    /// Where the provider installs the CLI. `None` where the machine's own CLI runs, as on the local provider. *Not
    /// built:* a provider that installs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<CliVersion>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct CliVersion(String);

impl std::fmt::Display for CliVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// How the hub's asking an agent what models it offers stands. What the agent offered is the observation
/// `ModelCatalog`. The hub keeps it in memory rather than storing it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelList {
    #[serde(flatten)]
    pub key: ModelListKey,
    pub lookup: ModelLookup,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ModelLookup {
    Asking,
    Answered,
    Failed {
        message: String,
    },
    /// A client shows the catalog, if there is one, and can ask again.
    #[serde(other)]
    Unknown,
}

impl std::fmt::Display for ModelListKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { agent, project, repository, provider, account, cli_version } = self;
        write!(f, "{} in {project} on {provider}", agent.as_str())?;
        if let Some(repository) = repository {
            write!(f, " for {repository}")?;
        }
        if let Some(account) = account {
            write!(f, " as {account}")?;
        }
        match cli_version {
            Some(version) => write!(f, " at {version}"),
            None => Ok(()),
        }
    }
}
