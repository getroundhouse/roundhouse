use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::agent_catalog::RefreshOutcome;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, ProviderName, RecordKey, Rev};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use tracing::warn;

use super::super::{Hub, observations};
use super::ephemeral::EphemeralSlot;
use super::lookup;
use crate::jobs::{Jobs, NotStarted};
use crate::store::Store;

/// A service or a machine's own CLI can change what it offers without telling the hub. Refresh on schedule once a list
/// reaches this age. *Unconfirmed.*
pub(super) const ASK_AGAIN_AFTER: Duration = Duration::from_hours(1);
const FIRST_RETRY: Duration = Duration::from_mins(1);

pub(crate) struct ModelLists {
    /// Held while a list changes and takes its revision, and while every record is listed, so a list of records has
    /// every model list whose revision it takes in.
    pub(super) changing: AsyncMutex<()>,
    pub(super) held: Mutex<HashMap<ModelListKey, Held>>,
    pub(super) changes: watch::Sender<()>,
    pub(super) wake: watch::Sender<u64>,
    /// Active ephemeral preflight slots. `None` once shutdown has begun so a lookup racing
    /// `stop_jobs()` cannot create a new ephemeral instance after `stop_preflight_workers()`.
    pub(super) ephemeral: Mutex<Option<Vec<EphemeralSlot>>>,
    pub(super) lookups: Jobs<ModelListKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LookupState {
    Asking,
    Answered,
    /// Ambient preflight ran cleanly and reported no signed-in credentials on the worker's machine.
    Unavailable(String),
    Failed(String),
}

impl LookupState {
    fn to_legacy(&self) -> ModelLookup {
        match self {
            Self::Asking => ModelLookup::Asking,
            Self::Answered => ModelLookup::Answered,
            Self::Unavailable(message) | Self::Failed(message) => ModelLookup::Failed { message: message.clone() },
        }
    }

    #[cfg(any(test, feature = "testing"))]
    fn from_legacy(lookup: ModelLookup) -> Self {
        match lookup {
            ModelLookup::Asking => Self::Asking,
            ModelLookup::Answered | ModelLookup::Unknown => Self::Answered,
            ModelLookup::Failed { message } => Self::Failed(message),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HeldEntry {
    pub(super) key: ModelListKey,
    pub(super) state: LookupState,
    pub(super) rev: Rev,
}

impl HeldEntry {
    pub(super) fn legacy(&self) -> ModelList {
        ModelList { key: self.key.clone(), lookup: self.state.to_legacy(), rev: self.rev }
    }
}

pub(super) struct Held {
    pub(super) entry: watch::Sender<HeldEntry>,
    changed: Instant,
    retry_after: Duration,
}

impl Default for ModelLists {
    fn default() -> Self {
        Self {
            changes: watch::Sender::new(()),
            wake: watch::Sender::new(0),
            changing: AsyncMutex::new(()),
            held: Mutex::new(HashMap::new()),
            ephemeral: Mutex::new(Some(Vec::new())),
            lookups: Jobs::new(),
        }
    }
}

impl ModelLists {
    pub(crate) async fn listed_with<T>(&self, list: impl Future<Output = T>) -> (T, Vec<ModelList>) {
        let _changing = self.changing.lock().await;
        let listed = list.await;
        (listed, self.held.lock().values().map(|held| held.entry.borrow().legacy()).collect())
    }

    pub(crate) fn stop(&self) {
        self.lookups.stop();
    }

    pub(in crate::hub) fn notify_catalog_changed(&self) {
        self.changes.send_replace(());
    }

    pub(super) fn notify_changed(&self) {
        self.changes.send_replace(());
        self.wake.send_modify(|n| *n = n.wrapping_add(1));
    }

    pub(super) fn unavailable_ambient_keys(&self, agent: AgentKind, provider: &ProviderName) -> HashSet<ModelListKey> {
        self.held
            .lock()
            .iter()
            .filter(|(key, entry)| {
                is_ambient_preflight(key, agent, provider)
                    && matches!(entry.entry.borrow().state, LookupState::Unavailable(_))
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) async fn seed(&self, list: ModelList) -> ModelList {
        let _changing = self.changing.lock().await;
        self.set(list.key, LookupState::from_legacy(list.lookup), list.rev)
    }

    /// Earliest instant at which any desired held list becomes due for a background refresh or retry.
    pub(super) fn next_due_at(
        &self,
        observations: &observations::Observations,
        desired: &HashSet<ModelListKey>,
    ) -> Option<Instant> {
        let held = self.held.lock();
        held.iter()
            .filter(|(key, _)| desired.contains(*key))
            .filter_map(|(key, entry)| match &entry.entry.borrow().state {
                LookupState::Answered | LookupState::Unavailable(_) => Some(entry.changed + ASK_AGAIN_AFTER),
                LookupState::Failed(_) if observations.keeps::<observations::ModelCatalog>(key) => {
                    Some(entry.changed + entry.retry_after)
                }
                LookupState::Asking | LookupState::Failed(_) => None,
            })
            .min()
    }

    /// `known` says the hub knows a catalog there, as the cache file can keep one that no list held now has.
    pub(super) fn due(&self, key: &ModelListKey, again: bool, known: bool) -> Due {
        let held = self.held.lock();
        let Some(held) = held.get(key) else {
            return Due::Yes;
        };
        let entry = held.entry.borrow().clone();
        let age = held.changed.elapsed();
        let due = match &entry.state {
            LookupState::Asking => false,
            _ if again => true,
            LookupState::Answered | LookupState::Unavailable(_) => age >= ASK_AGAIN_AFTER,
            LookupState::Failed(_) => known && age >= held.retry_after,
        };
        if due { Due::Yes } else { Due::No(Box::new(entry)) }
    }

    /// Nothing but the lookup's answer gives the list another revision while it asks, so a list let go of, or one made
    /// in its place since, isn't the one asked for.
    pub(super) fn asking_for(&self, key: &ModelListKey, asked: Rev) -> bool {
        self.held.lock().get(key).is_some_and(|held| {
            let entry = held.entry.borrow();
            entry.rev == asked && entry.state == LookupState::Asking
        })
    }

    pub(super) fn set(&self, key: ModelListKey, state: LookupState, rev: Rev) -> ModelList {
        let mut held = self.held.lock();
        let changed = Instant::now();
        let entry = HeldEntry { key: key.clone(), state, rev };
        let legacy = entry.legacy();
        let held = held.entry(key).or_insert_with(|| Held {
            entry: watch::Sender::new(entry.clone()),
            changed,
            retry_after: Duration::ZERO,
        });
        held.changed = changed;
        let settled = entry.state != LookupState::Asking;
        match &entry.state {
            LookupState::Failed(_) => held.retry_after = (held.retry_after * 2).clamp(FIRST_RETRY, ASK_AGAIN_AFTER),
            LookupState::Answered | LookupState::Unavailable(_) => held.retry_after = Duration::ZERO,
            LookupState::Asking => {}
        }
        held.entry.send_replace(entry);
        self.changes.send_replace(());
        if settled {
            self.wake.send_modify(|n| *n = n.wrapping_add(1));
        }
        legacy
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Due {
    No(Box<HeldEntry>),
    Yes,
}

impl Hub {
    /// After a failed refresh the picker still shows the saved choices. Retry in the background after a delay.
    /// Without a saved answer the picker offers Retry, so background reconciliation doesn't loop on a broken setup.
    pub(super) async fn ensure_model_list(
        self: &Arc<Self>,
        key: ModelListKey,
        again: bool,
    ) -> Result<ModelList, ApiError> {
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let known = self.observations.keeps::<observations::ModelCatalog>(&key);
        if let Due::No(entry) = lists.due(&key, again, known) {
            return Ok(entry.legacy());
        }
        let rev = self.blocking(Store::next_rev).await?;
        Ok(self.begin_lookup_locked(key, rev).0)
    }

    pub(super) async fn request_model_refresh(self: &Arc<Self>, key: ModelListKey) -> Result<RefreshOutcome, ApiError> {
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        if lists.held.lock().get(&key).is_some_and(|held| held.entry.borrow().state == LookupState::Asking) {
            return Ok(RefreshOutcome::AlreadyRefreshing);
        }
        let rev = self.blocking(Store::next_rev).await?;
        match self.start_lookup(key.clone(), rev) {
            Ok(()) => {
                let legacy = lists.set(key, LookupState::Asking, rev);
                self.notify(HubNotice::ModelList(legacy));
                Ok(RefreshOutcome::Started)
            }
            Err(NotStarted::KeyBusy) => Ok(RefreshOutcome::AlreadyRefreshing),
            Err(NotStarted::KindBusy) => Ok(RefreshOutcome::Unavailable {
                reason: "the hub is asking agents about as many places as it can at once; try again in a moment".into(),
            }),
            Err(NotStarted::Stopped) => Ok(RefreshOutcome::Unavailable { reason: "the hub is stopping".into() }),
        }
    }

    fn begin_lookup_locked(self: &Arc<Self>, key: ModelListKey, rev: Rev) -> (ModelList, Result<(), NotStarted>) {
        let lists = &self.model_lists;
        // `_changing` is held, so settlement cannot observe `held` before this insert finishes.
        let started = self.start_lookup(key.clone(), rev);
        let state = match started {
            Ok(()) => LookupState::Asking,
            Err(not) => {
                let message = match not {
                    NotStarted::KeyBusy | NotStarted::KindBusy => {
                        "the hub is asking agents about as many places as it can at once, so try again in a moment"
                    }
                    NotStarted::Stopped => "the hub is stopping",
                };
                LookupState::Failed(message.into())
            }
        };
        let legacy = lists.set(key, state, rev);
        self.notify(HubNotice::ModelList(legacy.clone()));
        (legacy, started)
    }

    /// One that failed or reported no ambient login with no catalog is asked for again, since a client with no Retry
    /// would otherwise be refused until another asked. One the cache file kept serves at once, while the agent is
    /// asked again.
    pub(super) async fn model_catalog(
        self: &Arc<Self>,
        key: ModelListKey,
        observations: observations::Changing<'_>,
    ) -> Result<ModelCatalog, ApiError> {
        let known = self.observations.value_of::<observations::ModelCatalog>(&key);
        let state = self.model_lists.held.lock().get(&key).map(|held| held.entry.borrow().state.clone());
        let retry_empty =
            matches!(state, Some(LookupState::Failed(_) | LookupState::Unavailable(_))) && known.is_none();
        self.ensure_model_list(key.clone(), retry_empty).await?;
        if let Some(kept) = known {
            return Ok(kept);
        }
        let Some(mut entry) = self.model_lists.held.lock().get(&key).map(|held| held.entry.subscribe()) else {
            return Err(ApiError::new(ErrorCode::Unavailable, "the hub let go of the list of models meanwhile"));
        };
        // Settlement needs the observation lock. The receiver identifies this list even if the key is reused.
        drop(observations);
        let (_, limits) = lookup::job(&key);
        let wait = limits.work + limits.after + Duration::from_secs(1);
        let answered = tokio::time::timeout(wait, entry.wait_for(|e| e.state != LookupState::Asking));
        let unavailable = |why: String| ApiError::new(ErrorCode::Unavailable, why);
        let answer = match answered.await {
            Ok(Ok(entry)) => entry.clone(),
            Ok(Err(_)) => return Err(unavailable("the hub let go of the list of models meanwhile".into())),
            Err(_) => return Err(unavailable("the agent didn't say which models it offers in time".into())),
        };
        let _reading = self.holding_observations().await;
        if entry.has_changed().is_err() {
            return Err(unavailable("the hub let go of the list of models meanwhile".into()));
        }
        match (self.observations.value_of::<observations::ModelCatalog>(&key), answer.state) {
            (Some(catalog), _) => Ok(catalog),
            (None, LookupState::Unavailable(reason) | LookupState::Failed(reason)) => Err(unavailable(reason)),
            (None, LookupState::Asking | LookupState::Answered) => {
                Err(unavailable("the agent didn't say which models it offers".into()))
            }
        }
    }
}

impl observations::Changing<'_> {
    // Reusing the key must wait for both the list and any saved observation to go.
    pub(in crate::hub) async fn forget_model_lists(self, is_gone: impl Fn(&ModelListKey) -> bool) {
        let lists = &self.hub.model_lists;
        let _changing = lists.changing.lock().await;
        let gone: Vec<ModelListKey> = {
            let mut held = lists.held.lock();
            let gone: Vec<_> = held.keys().filter(|key| is_gone(key)).cloned().collect();
            for key in &gone {
                held.remove(key);
                lists.lookups.call_off(key);
            }
            gone
        };
        for key in gone {
            match self.hub.blocking(Store::next_rev).await {
                Ok(rev) => self.hub.notify(HubNotice::Removed { record: RecordKey::ModelList(key), rev }),
                Err(e) => {
                    warn!(
                        name: "models.list_not_let_go",
                        list = %key,
                        error = e.message,
                        "Couldn't let go of a list of models"
                    );
                }
            }
        }
        self.forget_catalogs(is_gone).await;
        lists.notify_changed();
    }
}

pub(super) fn is_ambient_preflight(key: &ModelListKey, agent: AgentKind, provider: &ProviderName) -> bool {
    matches!(
        key,
        ModelListKey::Preflight { agent: a, provider: p, account: None, .. } if *a == agent && p == provider
    )
}
