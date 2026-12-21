use std::collections::HashMap;

use protocol::client::agent_catalog::{AgentDefault, Catalog, Choices, DefaultLogin, Entry};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::limits::Limit;
use protocol::model::{AccountId, AgentKind, ModelListKey};
use tokio::sync::watch;

use super::super::{Hub, observations};
use super::catalog::ModelSource;
use super::model_lists::LookupState;
use crate::store::{Scan, SessionLogin};

impl Hub {
    pub(crate) fn catalog_changes(&self) -> watch::Receiver<()> {
        self.model_lists.changes.subscribe()
    }

    pub(super) async fn default_login_for(
        &self,
        agent: AgentKind,
        heard: &HashMap<AccountId, Vec<Limit>>,
        now_ms: i64,
    ) -> Result<DefaultLogin, ApiError> {
        let heard = heard.clone();
        match self.on_logins(move |logins| logins.selected(agent, &SessionLogin::NoneYet, &heard, now_ms)).await {
            Ok(None) => Ok(DefaultLogin::Ambient),
            Ok(Some(selected)) => Ok(DefaultLogin::Account(selected.account)),
            Err(error) if error.code == ErrorCode::Conflict => Ok(DefaultLogin::Unavailable(error.message)),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn model_choices(&self, scan: Scan) -> Result<(Catalog, Option<i64>), ApiError> {
        // Snapshot connected providers before taking `holding_observations()` so lock order stays flat.
        let unavailable = self.unavailable_preflight_entries().await?;
        // As in records_list, both locks precede the read of the revision and account eligibility.
        let _observations = self.holding_observations().await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let (through, accounts, preferences) = self.blocking(move |store| store.catalog_accounts(&scan)).await?;
        let now = self.now_ms();
        let heard = self.observations.values_of::<observations::AccountLimits>();
        let mut expires = None;
        let mut entries = Vec::new();
        let mut defaults = Vec::new();

        for offer in &self.agents {
            match &offer.models {
                ModelSource::Static(catalog) => {
                    entries.push(Entry {
                        key: ModelListKey::Static { agent: offer.kind() },
                        choices: Choices::Ready(catalog.clone()),
                    });
                }
                ModelSource::Discoverable { .. } => {
                    let login = self.default_login_for(offer.kind(), &heard, now).await?;
                    if let DefaultLogin::Account(id) = &login
                        && let Some(end) = accounts
                            .iter()
                            .find(|row| row.id == *id && row.works_for(offer.kind(), now))
                            .and_then(|row| row.held_login.as_ref()?.ends_at_ms)
                    {
                        expires = expires.into_iter().chain([end]).min();
                    }
                    defaults.push(AgentDefault { agent: offer.kind(), login });
                }
            }
        }

        for (key, held) in lists.held.lock().iter() {
            if let Some(id) = key.account() {
                let Some(account) = accounts.iter().find(|row| row.id == *id && row.works_for(key.agent(), now)) else {
                    continue;
                };
                expires = expires.into_iter().chain(account.held_login.as_ref().and_then(|l| l.ends_at_ms)).min();
            }
            let previous = self.observation_value::<observations::ModelCatalog>(key);
            let choices = match &held.entry.borrow().state {
                LookupState::Asking => Choices::Refreshing { previous },
                LookupState::Unavailable(reason) => Choices::Unavailable { reason: reason.clone() },
                LookupState::Failed(message) => Choices::Failed { previous, message: message.clone() },
                LookupState::Answered => match previous {
                    Some(catalog) => Choices::Ready(catalog),
                    None => Choices::Failed { previous: None, message: "Models unavailable".into() },
                },
            };
            entries.push(Entry { key: key.clone(), choices });
        }

        for entry in unavailable {
            if !entries.iter().any(|existing| existing.key == entry.key) {
                entries.push(entry);
            }
        }

        Ok((Catalog { through, agents: self.agent_list(), entries, defaults, preferences: Some(preferences) }, expires))
    }

    pub(crate) fn save_model_preferences(
        &self,
        access: &crate::incoming::ClientAccess,
        requested: protocol::model_scale::ModelPreferences,
        deadline: std::time::Instant,
    ) -> Result<Option<protocol::model_scale::ModelPreferences>, ApiError> {
        let rev = requested.rev;
        let result = self.store.save_model_preferences(requested, Some(deadline), || access.authorize_registered())?;
        if result.as_ref().is_some_and(|saved| saved.rev != rev) {
            self.model_lists.changes.send_replace(());
        }
        access.authorize()?;
        Ok(result)
    }

    async fn unavailable_preflight_entries(&self) -> Result<Vec<Entry>, ApiError> {
        let connected = self.connected_preflight_providers().await;
        let mut entries = Vec::new();
        for offer in self.agents.iter().filter(|offer| offer.discovers_models()) {
            let agent = offer.kind();
            for provider in &connected {
                if let Some(reason) = self.preflight_unavailable_reason(agent, provider, None).await {
                    let key = self.preflight_key(agent, provider.clone(), None).await?;
                    entries.push(Entry { key, choices: Choices::Unavailable { reason } });
                }
            }
        }
        Ok(entries)
    }
}
