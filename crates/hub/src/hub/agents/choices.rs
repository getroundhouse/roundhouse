use std::collections::{HashMap, HashSet};

use protocol::capability::settings::ModelCatalog;
use protocol::client::ApiError;
use protocol::client::agent_catalog::{
    AgentAvailability, AgentDefault, AvailabilityStatus, Catalog, Choices, DefaultLogin, Entry,
};
use protocol::model::limits::Limit;
use protocol::model::{AccountId, AgentKind, ModelListKey, ProviderName};
use tokio::sync::watch;

use super::super::{Hub, observations};
use super::catalog::{ModelSource, leave_out_credit_models};
use super::model_lists::{Held, LookupState, is_ambient_preflight};
use crate::logins::DefaultChoice;
use crate::store::{AmbientLogins, CatalogSnapshot, Scan};

struct ProviderScope {
    name: ProviderName,
    per_workspace: bool,
    connected: bool,
}

impl Hub {
    pub(crate) fn catalog_changes(&self) -> watch::Receiver<()> {
        self.model_lists.changes.subscribe()
    }

    pub(super) async fn default_choice_for(
        &self,
        agent: AgentKind,
        heard: &HashMap<AccountId, Vec<Limit>>,
        now_ms: i64,
    ) -> Result<DefaultChoice, ApiError> {
        let heard = heard.clone();
        self.on_logins(move |logins| logins.default_choice(agent, &heard, now_ms)).await
    }

    pub(super) async fn default_login_for(
        &self,
        agent: AgentKind,
        heard: &HashMap<AccountId, Vec<Limit>>,
        now_ms: i64,
    ) -> Result<DefaultLogin, ApiError> {
        Ok(default_login_of(&self.default_choice_for(agent, heard, now_ms).await?))
    }

    pub(crate) async fn model_choices(&self, scan: Scan) -> Result<(Catalog, Option<i64>), ApiError> {
        // Snapshot configured and connected providers before taking `holding_observations()` so lock order stays flat.
        let scopes = self.provider_scopes().await;
        let unavailable = self.unavailable_preflight_entries(&scopes).await?;
        // As in records_list, both locks precede the read of the revision and account eligibility.
        let _observations = self.holding_observations().await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let CatalogSnapshot { through, accounts, preferences, ambient_logins, usage_credit_models } =
            self.blocking(move |store| store.catalog_snapshot(&scan)).await?;
        let now = self.now_ms();
        let (mut entries, defaults, choices_by_agent, mut expires) =
            self.collect_agent_defaults(&accounts, now).await?;

        let held = lists.held.lock();
        for (key, entry) in held.iter() {
            if let Some(id) = key.account() {
                let Some(account) = accounts.iter().find(|row| row.id == *id && row.works_for(key.agent(), now)) else {
                    continue;
                };
                expires = expires.into_iter().chain(account.held_login.as_ref().and_then(|l| l.ends_at_ms)).min();
            }
            entries.push(Entry { key: key.clone(), choices: self.choices_for(key, entry) });
        }
        for entry in unavailable {
            if !entries.iter().any(|existing| existing.key == entry.key) {
                entries.push(entry);
            }
        }
        if !usage_credit_models {
            for entry in &mut entries {
                if let Some(catalog) = listed(&mut entry.choices) {
                    leave_out_credit_models(catalog, &entry.key, &ambient_logins);
                }
            }
        }
        let availability = self.compute_availability(&scopes, &choices_by_agent, &held, &ambient_logins);
        drop(held);

        Ok((
            Catalog {
                through,
                agents: self.agent_list(),
                entries,
                defaults,
                preferences: Some(preferences),
                availability: Some(availability),
            },
            expires,
        ))
    }

    async fn collect_agent_defaults(
        &self,
        accounts: &[protocol::model::Account],
        now: i64,
    ) -> Result<(Vec<Entry>, Vec<AgentDefault>, HashMap<AgentKind, DefaultChoice>, Option<i64>), ApiError> {
        let heard = self.observations.values_of::<observations::AccountLimits>();
        let mut entries = Vec::new();
        let mut defaults = Vec::new();
        let mut choices_by_agent = HashMap::new();
        let mut expires = None;

        for offer in &self.agents {
            match &offer.models {
                ModelSource::Static(catalog) => {
                    entries.push(Entry {
                        key: ModelListKey::Static { agent: offer.kind() },
                        choices: Choices::Ready(catalog.clone()),
                    });
                }
                ModelSource::Discoverable { .. } => {
                    let choice = self.default_choice_for(offer.kind(), &heard, now).await?;
                    let login = default_login_of(&choice);
                    let earliest = accounts
                        .iter()
                        .filter(|row| row.works_for(offer.kind(), now))
                        .filter_map(|row| row.held_login.as_ref()?.ends_at_ms)
                        .min();
                    expires = expires.into_iter().chain(earliest).min();
                    defaults.push(AgentDefault { agent: offer.kind(), login });
                    choices_by_agent.insert(offer.kind(), choice);
                }
            }
        }
        Ok((entries, defaults, choices_by_agent, expires))
    }

    pub(crate) fn save_model_preferences(
        &self,
        access: &crate::incoming::ClientAccess,
        requested: protocol::model_scale::ModelPreferences,
        deadline: std::time::Instant,
    ) -> Result<Option<protocol::model_scale::ModelPreferences>, ApiError> {
        let rev = requested.rev;
        let result = self.store.save_model_preferences(requested, Some(deadline), || access.registered_json())?;
        if result.as_ref().is_some_and(|saved| saved.rev != rev) {
            self.model_lists.changes.send_replace(());
        }
        access.authorize_json()?;
        Ok(result)
    }

    fn choices_for(&self, key: &ModelListKey, held: &Held) -> Choices {
        let previous = self.observation_value::<observations::ModelCatalog>(key);
        match &held.entry.borrow().state {
            LookupState::Asking => Choices::Refreshing { previous },
            LookupState::Unavailable(reason) => Choices::Unavailable { reason: reason.clone() },
            LookupState::Failed(message) => Choices::Failed { previous, message: message.clone() },
            LookupState::Answered => match previous {
                Some(catalog) => Choices::Ready(catalog),
                None => Choices::Failed { previous: None, message: "Models unavailable".into() },
            },
        }
    }

    pub(in crate::hub) async fn ambient_login_reported(
        &self,
        agent: AgentKind,
        provider: &ProviderName,
        logged_in: bool,
    ) {
        let stale = if logged_in { self.model_lists.unavailable_ambient_keys(agent, provider) } else { HashSet::new() };
        if stale.is_empty() {
            self.wake_model_catalogs();
        } else {
            self.holding_observations().await.forget_model_lists(|key| stale.contains(key)).await;
        }
    }

    fn compute_availability(
        &self,
        scopes: &[ProviderScope],
        choices: &HashMap<AgentKind, DefaultChoice>,
        held: &HashMap<ModelListKey, Held>,
        ambient_logins: &AmbientLogins,
    ) -> Vec<AgentAvailability> {
        let cached_catalogs = self.observations.kept_of::<observations::ModelCatalog>();
        let mut availability = Vec::with_capacity(self.agents.len() * scopes.len());
        for offer in &self.agents {
            let agent = offer.kind();
            for scope in scopes {
                let status = match &offer.models {
                    ModelSource::Static(_) => AvailabilityStatus::Available,
                    ModelSource::Discoverable { .. } => match choices.get(&agent) {
                        Some(DefaultChoice::Account(_) | DefaultChoice::OutOfUsage(_)) => AvailabilityStatus::Available,
                        Some(DefaultChoice::Unavailable(_)) => AvailabilityStatus::Unconfigured,
                        Some(DefaultChoice::Ambient) | None if scope.per_workspace => AvailabilityStatus::Unconfigured,
                        Some(DefaultChoice::Ambient) | None => {
                            ambient_availability(agent, &scope.name, held, ambient_logins, &cached_catalogs)
                        }
                    },
                };
                availability.push(AgentAvailability { agent, provider: scope.name.clone(), status });
            }
        }
        availability
    }

    async fn provider_scopes(&self) -> Vec<ProviderScope> {
        let connected: HashSet<ProviderName> = self.connected_preflight_providers().await.into_iter().collect();
        let mut names: Vec<ProviderName> = self.providers().configured().map(|(name, _, _)| name.clone()).collect();
        names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        let mut scopes = Vec::with_capacity(names.len());
        for name in names {
            let per_workspace = !name.is_local() && self.uses_per_workspace_machines(&name).await;
            let connected = connected.contains(&name);
            scopes.push(ProviderScope { name, per_workspace, connected });
        }
        scopes
    }

    async fn unavailable_preflight_entries(&self, scopes: &[ProviderScope]) -> Result<Vec<Entry>, ApiError> {
        let mut entries = Vec::new();
        for offer in self.agents.iter().filter(|offer| offer.discovers_models()) {
            let agent = offer.kind();
            for scope in scopes.iter().filter(|scope| scope.connected && scope.per_workspace) {
                let key = self.preflight_key(agent, scope.name.clone(), None).await?;
                let reason = self.per_workspace_ambient_reason(agent, &scope.name);
                entries.push(Entry { key, choices: Choices::Unavailable { reason } });
            }
        }
        Ok(entries)
    }
}

fn ambient_availability(
    agent: AgentKind,
    provider: &ProviderName,
    held: &HashMap<ModelListKey, Held>,
    ambient_logins: &AmbientLogins,
    cached_catalogs: &[ModelListKey],
) -> AvailabilityStatus {
    let state = held
        .iter()
        .find(|(key, _)| is_ambient_preflight(key, agent, provider))
        .map(|(_, entry)| entry.entry.borrow().state.clone());
    match state {
        Some(LookupState::Answered) => AvailabilityStatus::Available,
        Some(LookupState::Unavailable(_)) => AvailabilityStatus::Unconfigured,
        other => {
            if let Some(login) = ambient_logins.get(&(provider.clone(), agent)) {
                return if login.logged_in { AvailabilityStatus::Available } else { AvailabilityStatus::Unconfigured };
            }
            if cached_catalogs.iter().any(|key| is_ambient_preflight(key, agent, provider)) {
                return AvailabilityStatus::Available;
            }
            if matches!(other, Some(LookupState::Failed(_))) {
                AvailabilityStatus::Unconfigured
            } else {
                AvailabilityStatus::Checking
            }
        }
    }
}

fn listed(choices: &mut Choices) -> Option<&mut ModelCatalog> {
    match choices {
        Choices::Ready(catalog) => Some(catalog),
        Choices::Refreshing { previous } | Choices::Failed { previous, .. } => previous.as_mut(),
        Choices::Unavailable { .. } => None,
    }
}

fn default_login_of(choice: &DefaultChoice) -> DefaultLogin {
    match choice {
        DefaultChoice::Ambient => DefaultLogin::Ambient,
        DefaultChoice::Account(selected) => DefaultLogin::Account(selected.account.clone()),
        DefaultChoice::OutOfUsage(reason) | DefaultChoice::Unavailable(reason) => {
            DefaultLogin::Unavailable(reason.clone())
        }
    }
}
