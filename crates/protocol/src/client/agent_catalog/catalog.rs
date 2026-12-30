use std::collections::HashSet;

use super::availability::{AgentAvailability, check_availability};
use crate::capability::settings::ModelCatalog;
use crate::model::{AccountId, AccountSource, AgentDescription, AgentKind, ModelListKey, ProviderName, Rev};
use crate::model_scale::ModelPreferences;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    #[n(1)]
    pub through: Rev,
    /// Every agent the hub supports, in the order offered for a new chat.
    #[n(2)]
    pub agents: Vec<AgentDescription>,
    /// All model catalogs the hub holds across every source (`Static`, `Direct`, and `Preflight`).
    #[n(3)]
    pub entries: Vec<Entry>,
    /// Which login the hub hands a new chat of each agent whose models depend on login or provider.
    #[n(4)]
    pub defaults: Vec<AgentDefault>,
    #[n(5)]
    pub preferences: Option<ModelPreferences>,
    /// Whether each supported agent is configured to run on each provider (`None` from older hubs).
    #[n(6)]
    pub availability: Option<Vec<AgentAvailability>>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentDefault {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub login: DefaultLogin,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultLogin {
    /// The worker machine's own login on the chosen provider.
    #[n(1)]
    Ambient,
    /// A working login held by the hub (explicit default or Automatic's current choice).
    #[n(2)]
    Account(#[n(1)] AccountId),
    /// No login can currently be handed to a new chat.
    #[n(3)]
    Unavailable(#[n(1)] String),
    #[n(4)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    #[n(1)]
    pub key: ModelListKey,
    #[n(2)]
    pub choices: Choices,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choices {
    #[n(1)]
    Ready(#[n(1)] ModelCatalog),
    #[n(2)]
    Refreshing {
        #[n(1)]
        previous: Option<ModelCatalog>,
    },
    #[n(3)]
    Failed {
        #[n(1)]
        message: String,
        #[n(2)]
        previous: Option<ModelCatalog>,
    },
    #[n(4)]
    Unavailable {
        #[n(1)]
        reason: String,
    },
}

impl Choices {
    pub fn catalog(&self) -> Option<&ModelCatalog> {
        match self {
            Self::Ready(catalog) => Some(catalog),
            Self::Refreshing { previous } | Self::Failed { previous, .. } => previous.as_ref(),
            Self::Unavailable { .. } => None,
        }
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    #[n(1)]
    pub put: Vec<Entry>,
    #[n(2)]
    pub remove: Vec<ModelListKey>,
    /// Present only when the default login selections changed.
    #[n(3)]
    pub defaults: Option<Vec<AgentDefault>>,
    /// Present only when the offered agent descriptions changed.
    #[n(4)]
    pub agents: Option<Vec<AgentDescription>>,
    #[n(5)]
    pub preferences: Option<ModelPreferences>,
    /// Present only when per-provider agent availability changed.
    #[n(6)]
    pub availability: Option<Vec<AgentAvailability>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved<'a> {
    /// Ready to use (`models.offered` is non-empty). Check `entry.key.is_refreshable()` before offering refresh.
    Ready { agent: &'a AgentDescription, models: &'a ModelCatalog, entry: &'a Entry },
    /// Discovery is running and no cached catalog exists yet.
    Loading { agent: &'a AgentDescription, entry: &'a Entry },
    /// Discovery failed and no cached catalog exists yet.
    Failed { agent: &'a AgentDescription, entry: &'a Entry, message: &'a str },
    /// Discovery answered with an empty model list.
    Empty { agent: &'a AgentDescription, entry: &'a Entry },
    /// Models cannot be offered here right now, such as when no login is available for this agent or provider.
    Unavailable { agent: &'a AgentDescription, reason: &'a str },
    /// Unknown agent or no catalog available for this provider/account.
    Missing,
}

impl Catalog {
    pub fn agent(&self, kind: AgentKind) -> Option<&AgentDescription> {
        if kind == AgentKind::Unknown {
            return None;
        }
        self.agents.iter().find(|agent| agent.kind == kind)
    }

    pub fn entry(&self, key: &ModelListKey) -> Option<&Entry> {
        self.entries.iter().find(|entry| &entry.key == key)
    }

    pub fn default_login(&self, agent: AgentKind) -> Option<&DefaultLogin> {
        if agent == AgentKind::Unknown {
            return None;
        }
        self.defaults.iter().find(|default| default.agent == agent).map(|default| &default.login)
    }

    /// Resolve `agent` and its models for a new chat or workspace running on `provider`.
    pub fn for_new_chat(&self, agent: AgentKind, provider: &ProviderName) -> Resolved<'_> {
        self.for_login(agent, provider, self.default_login(agent).unwrap_or(&DefaultLogin::Unknown))
    }

    pub fn for_login<'a>(&'a self, agent: AgentKind, provider: &ProviderName, login: &'a DefaultLogin) -> Resolved<'a> {
        let Some(base) = self.agent(agent) else { return Resolved::Missing };
        if let Some(entry) = self.static_entry(agent) {
            return resolve_entry(base, entry);
        }
        match login {
            DefaultLogin::Ambient => self.resolve_ambient(base, provider),
            DefaultLogin::Account(account) => self.resolve_account(base, provider, account),
            DefaultLogin::Unavailable(reason) => Resolved::Unavailable { agent: base, reason },
            DefaultLogin::Unknown => Resolved::Missing,
        }
    }

    pub fn for_composer(
        &self,
        chat: &crate::client::chat_controls::ChatControlState,
        provider: &ProviderName,
    ) -> Resolved<'_> {
        let agent = chat.composer.selection.agent;
        if agent == chat.agent.selection.agent {
            self.for_chat(chat, provider)
        } else {
            self.for_new_chat(agent, provider)
        }
    }

    pub fn for_chat(
        &self,
        chat: &crate::client::chat_controls::ChatControlState,
        provider: &ProviderName,
    ) -> Resolved<'_> {
        let agent = chat.agent.selection.agent;
        let Some(base) = self.agent(agent) else { return Resolved::Missing };
        if let Some(entry) = self.static_entry(agent) {
            return resolve_entry(base, entry);
        }
        match (chat.agent.account.source, chat.agent.account.id.as_ref()) {
            (Some(AccountSource::Ambient), _) => self.resolve_ambient(base, provider),
            (Some(AccountSource::Hub), Some(account)) => self.resolve_account(base, provider, account),
            _ => self.for_new_chat(agent, provider),
        }
    }

    fn static_entry(&self, agent: AgentKind) -> Option<&Entry> {
        self.entries.iter().find(|entry| matches!(entry.key, ModelListKey::Static { agent: k } if k == agent))
    }

    fn resolve_ambient<'a>(&'a self, base: &'a AgentDescription, provider: &ProviderName) -> Resolved<'a> {
        let found = self.entries.iter().find(|entry| {
            matches!(
                &entry.key,
                ModelListKey::Preflight { agent, provider: k_provider, account: None, .. }
                    if *agent == base.kind && k_provider == provider
            )
        });
        found.map_or(Resolved::Missing, |entry| resolve_entry(base, entry))
    }

    fn resolve_account<'a>(
        &'a self,
        base: &'a AgentDescription,
        provider: &ProviderName,
        account: &AccountId,
    ) -> Resolved<'a> {
        let direct = self.entries.iter().find(|entry| {
            matches!(
                &entry.key,
                ModelListKey::Direct { agent, account: k_account, .. }
                    if *agent == base.kind && k_account == account
            )
        });
        let found = direct.or_else(|| {
            self.entries.iter().find(|entry| {
                matches!(
                    &entry.key,
                    ModelListKey::Preflight {
                        agent,
                        provider: k_provider,
                        account: Some(k_account),
                        ..
                    } if *agent == base.kind && k_provider == provider && k_account == account
                )
            })
        });
        found.map_or(Resolved::Missing, |entry| resolve_entry(base, entry))
    }
}

fn resolve_entry<'a>(agent: &'a AgentDescription, entry: &'a Entry) -> Resolved<'a> {
    if let Some(models) = entry.choices.catalog().filter(|c| !c.offered.is_empty()) {
        return Resolved::Ready { agent, models, entry };
    }
    match &entry.choices {
        Choices::Ready(_) => Resolved::Empty { agent, entry },
        Choices::Refreshing { .. } => Resolved::Loading { agent, entry },
        Choices::Failed { message, .. } => Resolved::Failed { agent, entry, message },
        Choices::Unavailable { reason } => Resolved::Unavailable { agent, reason },
    }
}

fn keys(entries: &[Entry]) -> rrpc::Result<HashSet<&ModelListKey>> {
    let mut seen = HashSet::new();
    for entry in entries {
        if !seen.insert(&entry.key) {
            return Err(rrpc::Error::Malformed);
        }
    }
    Ok(seen)
}

fn check_agents(agents: &[AgentDescription]) -> rrpc::Result<()> {
    let mut seen = HashSet::new();
    for agent in agents {
        if agent.kind != AgentKind::Unknown && !seen.insert(agent.kind) {
            return Err(rrpc::Error::Malformed);
        }
    }
    Ok(())
}

fn check_defaults(defaults: &[AgentDefault]) -> rrpc::Result<()> {
    let mut seen = HashSet::new();
    for default in defaults {
        if default.agent != AgentKind::Unknown && !seen.insert(default.agent) {
            return Err(rrpc::Error::Malformed);
        }
    }
    Ok(())
}

impl rrpc::Apply<Change> for Catalog {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        if self.preferences.as_ref().is_some_and(|p| !p.valid()) {
            return Err(rrpc::Error::Malformed);
        }
        check_agents(&self.agents)?;
        keys(&self.entries)?;
        check_defaults(&self.defaults)?;
        if let Some(availability) = &self.availability {
            check_availability(availability)?;
        }
        Ok(())
    }

    fn apply(&mut self, change: Change, through: u64) -> rrpc::Result<()> {
        let mut changed = keys(&change.put)?;
        if change.remove.iter().any(|key| !changed.insert(key)) {
            return Err(rrpc::Error::Malformed);
        }
        if let Some(defaults) = &change.defaults {
            check_defaults(defaults)?;
        }
        if let Some(agents) = &change.agents {
            check_agents(agents)?;
        }
        if let Some(availability) = &change.availability {
            check_availability(availability)?;
        }
        if let Some(preferences) = change.preferences {
            if !preferences.valid() {
                return Err(rrpc::Error::Malformed);
            }
            self.preferences = Some(preferences);
        }
        self.entries.retain(|entry| !changed.contains(&entry.key));
        self.entries.extend(change.put);
        if let Some(defaults) = change.defaults {
            self.defaults = defaults;
        }
        if let Some(agents) = change.agents {
            self.agents = agents;
        }
        if let Some(availability) = change.availability {
            self.availability = Some(availability);
        }
        self.through = Rev::new(through);
        Ok(())
    }

    fn progress(&mut self, through: u64) -> rrpc::Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}
