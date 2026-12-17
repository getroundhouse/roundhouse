use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, ProjectId, ProviderName, RepositoryId, Rev};

/// The service whose catalog an adapter understands. How the account signs in is a separate choice.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ModelService {
    #[n(1)]
    OpenAi,
    #[serde(other)]
    #[n(2)]
    Unknown,
}

/// Identifies both the saved catalog and a lookup in progress. Only a CLI can see checkout and provider settings.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(try_from = "ListFields", into = "ListFields")]
pub enum ModelListKey {
    #[n(1)]
    Direct {
        #[n(1)]
        agent: AgentKind,
        #[n(2)]
        service: ModelService,
        #[n(3)]
        account: AccountId,
    },
    #[n(2)]
    Preflight {
        #[n(1)]
        agent: AgentKind,
        #[n(2)]
        project: ProjectId,
        /// Absent on lists from before a project could have several repositories.
        #[n(3)]
        repository: Option<RepositoryId>,
        #[n(4)]
        provider: ProviderName,
        /// `None` for the login the machine has itself.
        #[n(5)]
        account: Option<AccountId>,
        #[n(6)]
        cli_version: Option<CliVersion>,
    },
}

impl ModelListKey {
    pub fn agent(&self) -> AgentKind {
        match self {
            Self::Direct { agent, .. } | Self::Preflight { agent, .. } => *agent,
        }
    }

    pub fn account(&self) -> Option<&AccountId> {
        match self {
            Self::Direct { account, .. } => Some(account),
            Self::Preflight { account, .. } => account.as_ref(),
        }
    }
}

// Goes at client protocol 8. Versions 5 and 6 require repo and provider even for a service with neither.
#[derive(Serialize, Deserialize)]
struct ListFields {
    agent: AgentKind,
    #[serde(rename = "repo")]
    project: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository: Option<RepositoryId>,
    provider: ProviderName,
    account: Option<AccountId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cli_version: Option<CliVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service: Option<ModelService>,
}

impl TryFrom<ListFields> for ModelListKey {
    type Error = &'static str;

    fn try_from(fields: ListFields) -> Result<Self, Self::Error> {
        let ListFields { agent, project, repository, provider, account, cli_version, service } = fields;
        match service {
            Some(service) => Ok(Self::Direct { agent, service, account: account.ok_or("a service needs an account")? }),
            None => Ok(Self::Preflight { agent, project, repository, provider, account, cli_version }),
        }
    }
}

impl From<ModelListKey> for ListFields {
    fn from(key: ModelListKey) -> Self {
        match key {
            ModelListKey::Direct { agent, service, account } => Self {
                agent,
                service: Some(service),
                account: Some(account),
                project: "".into(),
                repository: None,
                provider: "".into(),
                cli_version: None,
            },
            ModelListKey::Preflight { agent, project, repository, provider, account, cli_version } => {
                Self { agent, project, repository, provider, account, cli_version, service: None }
            }
        }
    }
}

#[rrpc::message(transparent)]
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
        let (agent, project, repository, provider, account, cli_version) = match self {
            Self::Direct { agent, service, account } => {
                return write!(f, "{} from {service:?} as {account}", agent.as_str());
            }
            Self::Preflight { agent, project, repository, provider, account, cli_version } => {
                (agent, project, repository, provider, account, cli_version)
            }
        };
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
