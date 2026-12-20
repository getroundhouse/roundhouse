use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::agent_catalog::RefreshOutcome;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ModelList, ModelListKey, ModelLookup, RecordKey, Rev};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use tracing::warn;

use super::super::{Hub, observations};
use super::discovery::Freshness;
use super::ephemeral::EphemeralSlot;
use super::lookup;
use crate::jobs::{Ended, Jobs, NotStarted, step, uncut};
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

pub(super) struct Held {
    pub(super) list: watch::Sender<ModelList>,
    freshness: Freshness,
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
        (listed, self.held.lock().values().map(|held| held.list.borrow().clone()).collect())
    }

    pub(crate) fn stop(&self) {
        self.lookups.stop();
    }

    pub(super) fn notify_changed(&self) {
        self.changes.send_replace(());
        self.wake.send_modify(|n| *n = n.wrapping_add(1));
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) async fn seed(&self, list: ModelList) -> ModelList {
        let _changing = self.changing.lock().await;
        self.set(list.clone(), Freshness::Periodic);
        list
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
            .filter_map(|(key, entry)| {
                let list = entry.list.borrow();
                match &list.lookup {
                    ModelLookup::Answered if entry.freshness == Freshness::Periodic => {
                        Some(entry.changed + ASK_AGAIN_AFTER)
                    }
                    ModelLookup::Failed { .. } if observations.keeps::<observations::ModelCatalog>(key) => {
                        Some(entry.changed + entry.retry_after)
                    }
                    ModelLookup::Asking | ModelLookup::Answered | ModelLookup::Failed { .. } | ModelLookup::Unknown => {
                        None
                    }
                }
            })
            .min()
    }

    /// `known` says the hub knows a catalog there, as the cache file can keep one that no list held now has.
    pub(super) fn due(&self, key: &ModelListKey, freshness: Freshness, again: bool, known: bool) -> Due {
        let pinned = freshness == Freshness::UntilKeyChanges;
        let held = self.held.lock();
        let Some(held) = held.get(key) else {
            return if known && pinned && !again { Due::Known } else { Due::Yes };
        };
        let list = held.list.borrow().clone();
        let age = held.changed.elapsed();
        let due = match &list.lookup {
            ModelLookup::Asking => false,
            _ if again => true,
            ModelLookup::Failed { .. } => known && age >= held.retry_after,
            ModelLookup::Answered => !pinned && age >= ASK_AGAIN_AFTER,
            ModelLookup::Unknown => !pinned,
        };
        if due { Due::Yes } else { Due::No(Box::new(list)) }
    }

    /// Nothing but the lookup's answer gives the list another revision while it asks, so a list let go of, or one made
    /// in its place since, isn't the one asked for.
    fn asking_for(&self, key: &ModelListKey, asked: Rev) -> bool {
        self.held.lock().get(key).is_some_and(|held| {
            let list = held.list.borrow();
            list.rev == asked && list.lookup == ModelLookup::Asking
        })
    }

    pub(super) fn set(&self, list: ModelList, freshness: Freshness) {
        let mut held = self.held.lock();
        let changed = Instant::now();
        let held = held.entry(list.key.clone()).or_insert_with(|| Held {
            list: watch::Sender::new(list.clone()),
            freshness,
            changed,
            retry_after: Duration::ZERO,
        });
        held.freshness = freshness;
        held.changed = changed;
        let settled = matches!(list.lookup, ModelLookup::Answered | ModelLookup::Failed { .. });
        match list.lookup {
            ModelLookup::Failed { .. } => held.retry_after = (held.retry_after * 2).clamp(FIRST_RETRY, ASK_AGAIN_AFTER),
            ModelLookup::Answered => held.retry_after = Duration::ZERO,
            ModelLookup::Asking | ModelLookup::Unknown => {}
        }
        held.list.send_replace(list);
        self.changes.send_replace(());
        if settled {
            self.wake.send_modify(|n| *n = n.wrapping_add(1));
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Due {
    No(Box<ModelList>),
    Known,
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
        let freshness = self.model_freshness(&key).await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let known = self.observations.keeps::<observations::ModelCatalog>(&key);
        let due = lists.due(&key, freshness, again, known);
        if let Due::No(list) = due {
            return Ok(*list);
        }
        let rev = self.blocking(Store::next_rev).await?;
        if let Due::Known = due {
            let list = ModelList { key, lookup: ModelLookup::Answered, rev };
            lists.set(list.clone(), freshness);
            self.notify(HubNotice::ModelList(list.clone()));
            return Ok(list);
        }
        Ok(self.begin_lookup_locked(key, rev, freshness).0)
    }

    pub(super) async fn request_model_refresh(self: &Arc<Self>, key: ModelListKey) -> Result<RefreshOutcome, ApiError> {
        let freshness = self.model_freshness(&key).await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        if lists.held.lock().get(&key).is_some_and(|held| held.list.borrow().lookup == ModelLookup::Asking) {
            return Ok(RefreshOutcome::AlreadyRefreshing);
        }
        let rev = self.blocking(Store::next_rev).await?;
        match self.start_lookup(key.clone(), rev) {
            Ok(()) => {
                let asking = ModelList { key, lookup: ModelLookup::Asking, rev };
                lists.set(asking.clone(), freshness);
                self.notify(HubNotice::ModelList(asking));
                Ok(RefreshOutcome::Started)
            }
            Err(NotStarted::KeyBusy) => Ok(RefreshOutcome::AlreadyRefreshing),
            Err(NotStarted::KindBusy) => Ok(RefreshOutcome::Unavailable {
                reason: "the hub is asking agents about as many places as it can at once; try again in a moment".into(),
            }),
            Err(NotStarted::Stopped) => Ok(RefreshOutcome::Unavailable { reason: "the hub is stopping".into() }),
        }
    }

    fn begin_lookup_locked(
        self: &Arc<Self>,
        key: ModelListKey,
        rev: Rev,
        freshness: Freshness,
    ) -> (ModelList, Result<(), NotStarted>) {
        let lists = &self.model_lists;
        // `_changing` is held, so settlement cannot observe `held` before this insert finishes.
        let started = self.start_lookup(key.clone(), rev);
        let list = match started {
            Ok(()) => ModelList { key, lookup: ModelLookup::Asking, rev },
            Err(not) => {
                let message = match not {
                    NotStarted::KeyBusy | NotStarted::KindBusy => {
                        "the hub is asking agents about as many places as it can at once, so try again in a moment"
                    }
                    NotStarted::Stopped => "the hub is stopping",
                };
                ModelList { key, lookup: ModelLookup::Failed { message: message.into() }, rev }
            }
        };
        lists.set(list.clone(), freshness);
        self.notify(HubNotice::ModelList(list.clone()));
        (list, started)
    }

    /// One that failed with no catalog is asked for again, since a client with no Retry would otherwise be refused
    /// until another asked. One the cache file kept serves at once, while the agent is asked again.
    pub(super) async fn model_catalog(
        self: &Arc<Self>,
        key: ModelListKey,
        observations: observations::Changing<'_>,
    ) -> Result<ModelCatalog, ApiError> {
        let known = self.observations.value_of::<observations::ModelCatalog>(&key);
        let held = self.model_lists.held.lock().get(&key).map(|held| held.list.borrow().lookup.clone());
        let failed_with_none = matches!(held, Some(ModelLookup::Failed { .. })) && known.is_none();
        self.ensure_model_list(key.clone(), failed_with_none).await?;
        if let Some(kept) = known {
            return Ok(kept);
        }
        let Some(mut list) = self.model_lists.held.lock().get(&key).map(|held| held.list.subscribe()) else {
            return Err(ApiError::new(ErrorCode::Unavailable, "the hub let go of the list of models meanwhile"));
        };
        // Settlement needs the observation lock. The receiver identifies this list even if the key is reused.
        drop(observations);
        let (_, limits) = lookup::job(&key);
        let wait = limits.work + limits.after + Duration::from_secs(1);
        let answered = tokio::time::timeout(wait, list.wait_for(|list| list.lookup != ModelLookup::Asking));
        let unavailable = |why: String| ApiError::new(ErrorCode::Unavailable, why);
        let answer = match answered.await {
            Ok(Ok(list)) => list.clone(),
            Ok(Err(_)) => return Err(unavailable("the hub let go of the list of models meanwhile".into())),
            Err(_) => return Err(unavailable("the agent didn't say which models it offers in time".into())),
        };
        let _reading = self.holding_observations().await;
        if list.has_changed().is_err() {
            return Err(unavailable("the hub let go of the list of models meanwhile".into()));
        }
        match (self.observations.value_of::<observations::ModelCatalog>(&key), answer.lookup) {
            (Some(catalog), _) => Ok(catalog),
            (None, ModelLookup::Failed { message }) => Err(unavailable(message)),
            (None, ModelLookup::Asking | ModelLookup::Answered | ModelLookup::Unknown) => {
                Err(unavailable("the agent didn't say which models it offers".into()))
            }
        }
    }

    pub(super) fn start_lookup(self: &Arc<Self>, key: ModelListKey, asked: Rev) -> Result<(), NotStarted> {
        let slot = EphemeralSlot::default();
        let (hub, lookup, work_slot) = (Arc::clone(self), key.clone(), Arc::clone(&slot));
        let work = async move {
            step("asking the agent which models it offers");
            let answer = hub.look_up_models(&lookup, &work_slot).await;
            uncut(async move { hub.settle_model_list(&lookup, asked, answer).await }).await;
        };
        let (hub, ending) = (Arc::clone(self), key.clone());
        let after = move |ended: Ended| async move {
            if !ended.finished_or_ran_uncut() {
                let failed =
                    ApiError::new(ErrorCode::Unavailable, "the agent didn't say which models it offers in time");
                hub.settle_model_list(&ending, asked, Err(failed)).await;
            }
            hub.cleanup_ephemeral(&slot).await;
        };
        let (kind, limits) = lookup::job(&key);
        self.model_lists.lookups.start(kind, key, limits, work, after)
    }

    pub(super) async fn settle_model_list(
        &self,
        key: &ModelListKey,
        asked: Rev,
        answer: Result<ModelCatalog, ApiError>,
    ) {
        // The records feed takes the observation lock first too. Publish the answer and its
        // status together so a reader can't see a new catalog with the previous lookup.
        let observations = self.holding_observations().await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        if !lists.asking_for(key, asked) {
            return;
        }
        let answer = match answer {
            Ok(catalog) => observations
                .read::<observations::ModelCatalog>(key.clone(), catalog, self.now_ms())
                .await
                .map_err(|e| {
                    let message = format!("the hub couldn't keep which models the agent offers: {}", e.message);
                    ApiError::new(e.code, message)
                }),
            Err(e) => Err(e),
        };
        let Some((was, freshness)) =
            lists.held.lock().get(key).map(|held| (held.list.borrow().clone(), held.freshness))
        else {
            return;
        };
        // Without a new revision, clients go on showing the copy they have, but a check waiting still hears.
        let rev = match self.blocking(Store::next_rev).await {
            Ok(rev) => rev,
            Err(e) => {
                warn!(
                    name: "models.unrecorded",
                    list = %key,
                    error = e.message,
                    "Couldn't record which models an agent offers"
                );
                was.rev
            }
        };
        let list = match answer {
            Ok(()) => ModelList { lookup: ModelLookup::Answered, rev, ..was },
            Err(e) => ModelList { lookup: ModelLookup::Failed { message: e.message }, rev, ..was },
        };
        lists.set(list.clone(), freshness);
        self.notify(HubNotice::ModelList(list));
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
