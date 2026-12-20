use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, ProviderName, Rev};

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

/// Identifies both the saved catalog and a lookup in progress.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "source", rename_all = "snake_case")]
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
        provider: ProviderName,
        /// `None` for the login the machine has itself.
        #[n(3)]
        account: Option<AccountId>,
        /// `None` only when no CLI version is known (such as an unprobed or missing local system CLI).
        /// Becomes required once agent availability per provider is modeled separately from the catalog.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(4)]
        cli_version: Option<CliVersion>,
    },
    /// Shipped with this hub build. Never cached in observations or refreshed.
    #[n(3)]
    Static {
        #[n(1)]
        agent: AgentKind,
    },
}

impl ModelListKey {
    pub fn agent(&self) -> AgentKind {
        match self {
            Self::Direct { agent, .. } | Self::Preflight { agent, .. } | Self::Static { agent } => *agent,
        }
    }

    pub fn account(&self) -> Option<&AccountId> {
        match self {
            Self::Direct { account, .. } => Some(account),
            Self::Preflight { account, .. } => account.as_ref(),
            Self::Static { .. } => None,
        }
    }

    pub fn provider(&self) -> Option<&ProviderName> {
        match self {
            Self::Preflight { provider, .. } => Some(provider),
            Self::Direct { .. } | Self::Static { .. } => None,
        }
    }

    pub fn is_refreshable(&self) -> bool {
        !matches!(self, Self::Static { .. })
    }
}

#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct CliVersion(String);

impl CliVersion {
    pub fn new(version: impl Into<String>) -> Self {
        Self(version.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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
        let (agent, provider, account, cli_version) = match self {
            Self::Direct { agent, service, account } => {
                return write!(f, "{} from {service:?} as {account}", agent.as_str());
            }
            Self::Static { agent } => return write!(f, "{} (static)", agent.as_str()),
            Self::Preflight { agent, provider, account, cli_version } => (agent, provider, account, cli_version),
        };
        write!(f, "{} on {provider}", agent.as_str())?;
        if let Some(account) = account {
            write!(f, " as {account}")?;
        }
        match cli_version {
            Some(version) => write!(f, " at {version}"),
            None => Ok(()),
        }
    }
}
