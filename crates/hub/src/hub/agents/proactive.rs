//! Hub-driven proactive discovery and periodic refresh for dynamic model catalogs.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use protocol::client::agent_catalog::DefaultLogin;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, ProviderName, ProviderStatus};
use tokio::time::Instant;
use tracing::warn;

use super::super::Hub;
use super::super::observations::{self, AccountLimits};
use super::model_lists::Due;
use crate::incoming::Endpoint;
use crate::jobs::NotStarted;
use crate::store::Store;

const MIN_WAKE_WAIT: Duration = Duration::from_secs(1);

impl Hub {
    /// Notifies catalog subscribers and wakes the proactive reconciliation loop.
    pub(crate) fn wake_model_catalogs(&self) {
        self.model_lists.notify_changed();
    }

    /// Runs while the hub serves, warming desired dynamic catalogs on startup and whenever providers, accounts,
    /// defaults, local CLI selections, or open ambient sessions change, and refreshing stale catalogs on schedule.
    pub(crate) async fn watch_model_catalogs(self: Arc<Self>) {
        let mut providers = self.provider_changes();
        let mut wake = self.model_lists.wake.subscribe();
        let mut freed = self.model_lists.lookups.slot_freed();
        loop {
            let _ = freed.borrow_and_update();
            let (desired, deferred) = self.reconcile_model_catalogs().await;
            let next_due = self.model_lists.next_due_at(&self.observations, &desired);
            let sleep_until = next_due.map(|at| at.max(Instant::now() + MIN_WAKE_WAIT));
            tokio::select! {
                changed = providers.changed() => {
                    if changed.is_err() { return; }
                    self.model_lists.changes.send_replace(());
                }
                signal = wake.changed() => {
                    if signal.is_err() { return; }
                }
                slot = freed.changed(), if deferred => {
                    if slot.is_err() { return; }
                }
                () = wait_until(sleep_until) => {}
            }
        }
    }

    pub(crate) async fn reconcile_model_catalogs(self: &Arc<Self>) -> (HashSet<ModelListKey>, bool) {
        let keys = match self.desired_model_keys().await {
            Ok(keys) => keys,
            Err(error) => {
                warn!(
                    name: "models.reconcile_unread",
                    error = error.message,
                    "Couldn't decide which model catalogs to warm"
                );
                return (HashSet::new(), false);
            }
        };
        let desired: HashSet<ModelListKey> = keys.iter().cloned().collect();
        self.forget_stale_preflight_versions(&keys).await;
        let _observations = self.holding_observations().await;
        let mut deferred = false;
        for key in keys {
            match self.warm_model_list(key.clone()).await {
                Ok(was_deferred) => deferred |= was_deferred,
                Err(error) => {
                    warn!(
                        name: "models.reconcile_failed",
                        list = %key,
                        error = error.message,
                        "Couldn't start a proactive model catalog lookup"
                    );
                }
            }
        }
        (desired, deferred)
    }

    /// Proactive warmup for `key`. Returns `Ok(true)` if deferred because every lookup slot of its kind is busy,
    /// leaving the entry untouched so reconciliation retries as soon as a slot opens.
    async fn warm_model_list(self: &Arc<Self>, key: ModelListKey) -> Result<bool, ApiError> {
        let freshness = self.model_freshness(&key).await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let known = self.observations.keeps::<observations::ModelCatalog>(&key);
        let due = lists.due(&key, freshness, false, known);
        if let Due::No(_) = due {
            return Ok(false);
        }
        let rev = self.blocking(Store::next_rev).await?;
        if let Due::Known = due {
            let list = ModelList { key, lookup: ModelLookup::Answered, rev };
            lists.set(list.clone(), freshness);
            self.notify(HubNotice::ModelList(list));
            return Ok(false);
        }
        match self.start_lookup(key.clone(), rev) {
            Ok(()) => {
                let asking = ModelList { key, lookup: ModelLookup::Asking, rev };
                lists.set(asking.clone(), freshness);
                self.notify(HubNotice::ModelList(asking));
                Ok(false)
            }
            Err(NotStarted::KindBusy) => Ok(true),
            Err(NotStarted::KeyBusy | NotStarted::Stopped) => Ok(false),
        }
    }

    async fn forget_stale_preflight_versions(&self, desired: &[ModelListKey]) {
        let expected: HashMap<_, _> = desired
            .iter()
            .filter_map(|key| match key {
                ModelListKey::Preflight { agent, provider, account, cli_version } => {
                    Some(((*agent, provider.clone(), account.clone()), cli_version.clone()))
                }
                ModelListKey::Direct { .. } | ModelListKey::Static { .. } => None,
            })
            .collect();
        if expected.is_empty() {
            return;
        }
        let is_stale = |key: &ModelListKey| match key {
            ModelListKey::Preflight { agent, provider, account, cli_version } => {
                expected.get(&(*agent, provider.clone(), account.clone())).is_some_and(|want| want != cli_version)
            }
            ModelListKey::Direct { .. } | ModelListKey::Static { .. } => false,
        };
        let observations = self.holding_observations().await;
        let has_stale = self.observations.kept_of::<observations::ModelCatalog>().iter().any(&is_stale)
            || self.model_lists.held.lock().keys().any(&is_stale);
        if has_stale {
            observations.forget_model_lists(is_stale).await;
        }
    }

    async fn desired_model_keys(&self) -> Result<Vec<ModelListKey>, ApiError> {
        if !self.agents.iter().any(super::catalog::AgentOffer::discovers_models) {
            return Ok(Vec::new());
        }
        let ambient_sessions = self.blocking(crate::store::Store::open_ambient_agent_providers).await?;
        let now = self.now_ms();
        let heard = self.observations.values_of::<AccountLimits>();
        let connected = self.connected_preflight_providers().await;
        let ambient_pairs: HashSet<(AgentKind, ProviderName)> = ambient_sessions.into_iter().collect();
        let mut keys = Vec::new();
        for offer in self.agents.iter().filter(|offer| offer.discovers_models()) {
            let agent = offer.kind();
            let held = self.blocking(move |store| store.held_logins(agent)).await?;
            let default = self.default_login_for(agent, &heard, now).await?;
            let mut non_direct_accounts = Vec::new();
            for login in held.into_iter().filter(|h| h.login.works_at(now)) {
                if let Some(service) = offer.direct_service_for(login.sign_in) {
                    keys.push(ModelListKey::Direct { agent, service, account: login.account });
                } else {
                    non_direct_accounts.push(login.account);
                }
            }
            for provider in &connected {
                for account in &non_direct_accounts {
                    keys.push(self.preflight_key(agent, provider.clone(), Some(account.clone())).await?);
                }
                if (default == DefaultLogin::Ambient || ambient_pairs.contains(&(agent, provider.clone())))
                    && self.preflight_unavailable_reason(agent, provider, None).await.is_none()
                {
                    keys.push(self.preflight_key(agent, provider.clone(), None).await?);
                }
            }
        }
        Ok(keys)
    }

    pub(super) async fn connected_preflight_providers(&self) -> Vec<ProviderName> {
        let configured = self.providers();
        let records = self.provider_records.lock().await;
        records
            .iter()
            .filter(|row| row.status == ProviderStatus::Connected)
            .filter(|row| configured.get(&row.name).is_some_and(|p| Endpoint::dialed_by(p.workers_reach()).is_some()))
            .map(|row| row.name.clone())
            .collect()
    }
}

#[expect(clippy::disallowed_methods, reason = "waits until the next model catalog refresh or retry backoff deadline")]
async fn wait_until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}
