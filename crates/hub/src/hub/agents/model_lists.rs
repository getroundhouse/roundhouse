use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ModelList, ModelListKey, ModelLookup, RecordKey, Rev};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use tracing::warn;

use super::super::{Hub, observations};
use crate::jobs::{Ended, JobKind, Jobs, Limits, NotStarted, step, uncut};
use crate::store::Store;

/// A service or a machine's own CLI can change what it offers without telling the hub. Ask again on the next
/// use of a list this old. *Unconfirmed.*
const ASK_AGAIN_AFTER: Duration = Duration::from_hours(1);
const FIRST_RETRY: Duration = Duration::from_mins(1);

/// Allow time for a service to refuse a token and answer again after renewal. For a CLI lookup this also covers
/// the provider's answer to `OpenPreflight`, preflight's own limit and the grace its process has to end.
const LOOKUP: Limits = Limits { work: Duration::from_secs(60), after: Duration::from_secs(5) };

const WAIT_FOR_LOOKUP: Duration = LOOKUP.work.saturating_add(LOOKUP.after).saturating_add(Duration::from_secs(1));

pub(crate) struct ModelLists {
    /// Held while a list changes and takes its revision, and while every record is listed, so a list of records has
    /// every model list whose revision it takes in.
    changing: AsyncMutex<()>,
    held: Mutex<HashMap<ModelListKey, Held>>,
    lookups: Jobs<ModelListKey>,
}

struct Held {
    list: watch::Sender<ModelList>,
    changed: Instant,
    retry_after: Duration,
}

impl Default for ModelLists {
    fn default() -> Self {
        Self { changing: AsyncMutex::new(()), held: Mutex::new(HashMap::new()), lookups: Jobs::new() }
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

    #[cfg(any(test, feature = "testing"))]
    pub(crate) async fn seed(&self, list: ModelList) -> ModelList {
        let _changing = self.changing.lock().await;
        self.set(list.clone());
        list
    }

    /// `known` says the hub knows a catalog there, as the cache file can keep one that no list held now has.
    fn due(&self, key: &ModelListKey, again: bool, known: bool) -> Due {
        let pinned = matches!(key, ModelListKey::Preflight { cli_version: Some(_), .. });
        let held = self.held.lock();
        let Some(held) = held.get(key) else {
            // Of a CLI a provider installed, whose version says what it offers, so it needn't be asked again.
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

    fn set(&self, list: ModelList) {
        let mut held = self.held.lock();
        let changed = Instant::now();
        let held = held.entry(list.key.clone()).or_insert_with(|| Held {
            list: watch::Sender::new(list.clone()),
            changed,
            retry_after: Duration::ZERO,
        });
        held.changed = changed;
        match list.lookup {
            ModelLookup::Failed { .. } => held.retry_after = (held.retry_after * 2).clamp(FIRST_RETRY, ASK_AGAIN_AFTER),
            ModelLookup::Answered => held.retry_after = Duration::ZERO,
            ModelLookup::Asking | ModelLookup::Unknown => {}
        }
        held.list.send_replace(list);
    }
}

#[derive(Debug, PartialEq)]
enum Due {
    No(Box<ModelList>),
    Known,
    Yes,
}

impl Hub {
    /// After a failed refresh the picker still shows the saved choices. Retry on demand after a delay.
    /// Without a saved answer the picker offers Retry, so each read needn't start another lookup.
    pub(super) async fn ensure_model_list(
        self: &Arc<Self>,
        key: ModelListKey,
        again: bool,
    ) -> Result<ModelList, ApiError> {
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let known = self.observations.keeps::<observations::ModelCatalog>(&key);
        let due = lists.due(&key, again, known);
        if let Due::No(list) = due {
            return Ok(*list);
        }
        let rev = self.blocking(Store::next_rev).await?;
        if let Due::Known = due {
            let list = ModelList { key, lookup: ModelLookup::Answered, rev };
            lists.set(list.clone());
            self.notify(HubNotice::ModelList(list.clone()));
            return Ok(list);
        }
        // Held before the lookup starts, so its answer, however soon it lands, finds the list it's for.
        let asking = ModelList { key: key.clone(), lookup: ModelLookup::Asking, rev };
        lists.set(asking.clone());
        let list = match self.start_lookup(key.clone(), rev) {
            Ok(()) => asking,
            Err(not) => {
                let message = match not {
                    NotStarted::KeyBusy | NotStarted::KindBusy => {
                        "the hub is asking agents about as many places as it can at once, so try again in a moment"
                    }
                    NotStarted::Stopped => "the hub is stopping",
                };
                let failed = ModelList { key, lookup: ModelLookup::Failed { message: message.into() }, rev };
                lists.set(failed.clone());
                failed
            }
        };
        self.notify(HubNotice::ModelList(list.clone()));
        Ok(list)
    }

    /// One that failed with no catalog is asked for again, since a client with no Retry, such as the command line,
    /// would otherwise be refused until another asked. One the cache file kept serves at once, while the agent is asked
    /// again.
    pub(super) async fn model_catalog(self: &Arc<Self>, key: ModelListKey) -> Result<ModelCatalog, ApiError> {
        let known = self.observations.value_of::<observations::ModelCatalog>(&key);
        let held = self.model_lists.held.lock().get(&key).map(|held| held.list.borrow().lookup.clone());
        let failed_with_none = matches!(held, Some(ModelLookup::Failed { .. })) && known.is_none();
        self.ensure_model_list(key.clone(), failed_with_none).await?;
        if let (None, Some(kept)) = (held, known) {
            return Ok(kept);
        }
        let Some(mut list) = self.model_lists.held.lock().get(&key).map(|held| held.list.subscribe()) else {
            return Err(ApiError::new(ErrorCode::Unavailable, "the hub let go of the list of models meanwhile"));
        };
        let answered = tokio::time::timeout(WAIT_FOR_LOOKUP, list.wait_for(|list| list.lookup != ModelLookup::Asking));
        let unavailable = |why: String| ApiError::new(ErrorCode::Unavailable, why);
        let list = match answered.await {
            Ok(Ok(list)) => list.clone(),
            Ok(Err(_)) => return Err(unavailable("the hub let go of the list of models meanwhile".into())),
            Err(_) => return Err(unavailable("the agent didn't say which models it offers in time".into())),
        };
        match (self.observations.value_of::<observations::ModelCatalog>(&key), list.lookup) {
            (Some(catalog), _) => Ok(catalog),
            (None, ModelLookup::Failed { message }) => Err(unavailable(message)),
            (None, ModelLookup::Asking | ModelLookup::Answered | ModelLookup::Unknown) => {
                Err(unavailable("the agent didn't say which models it offers".into()))
            }
        }
    }

    pub(crate) async fn forget_model_lists(&self, is_gone: impl Fn(&ModelListKey) -> bool) {
        let lists = &self.model_lists;
        let changing = lists.changing.lock().await;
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
            match self.blocking(Store::next_rev).await {
                Ok(rev) => self.notify(HubNotice::Removed { record: RecordKey::ModelList(key), rev }),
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
        drop(changing);
        // What each offered goes with it, and so does one the cache file kept that no list held. After the lock a
        // list's change takes, as `settle_model_list` says, and picked out under the observation's lock, so an answer
        // that found its list still held is forgotten too, and one that asks from now finds it gone.
        self.observations_gone_where::<observations::ModelCatalog>(&is_gone).await;
    }

    fn start_lookup(self: &Arc<Self>, key: ModelListKey, asked: Rev) -> Result<(), NotStarted> {
        let hub = Arc::clone(self);
        let lookup = key.clone();
        let work = async move {
            step("asking the agent which models it offers");
            let answer = hub.look_up_models(&lookup).await;
            uncut(async move { hub.settle_model_list(&lookup, asked, answer).await }).await;
        };
        let (hub, ending) = (Arc::clone(self), key.clone());
        let after = move |ended: Ended| async move {
            if !ended.finished_or_ran_uncut() {
                let failed =
                    ApiError::new(ErrorCode::Unavailable, "the agent didn't say which models it offers in time");
                hub.settle_model_list(&ending, asked, Err(failed)).await;
            }
        };
        self.model_lists.lookups.start(JobKind::LookUpModels, key, LOOKUP, work, after)
    }

    /// The answer is kept as an observation first, so a client told the list answered has what it offers. That's before
    /// the lock a list's change takes, since listing every record takes that lock under the observation's lock. So
    /// whether the list is still held is asked under the observation's lock. An answer the hub couldn't keep records
    /// the list as failed, so a client offers Retry.
    async fn settle_model_list(&self, key: &ModelListKey, asked: Rev, answer: Result<ModelCatalog, ApiError>) {
        let lists = &self.model_lists;
        let answer = match answer {
            Ok(catalog) => {
                let still = || lists.asking_for(key, asked);
                let read = self.observation_read_while::<observations::ModelCatalog>(
                    key.clone(),
                    catalog,
                    self.now_ms(),
                    still,
                );
                read.await.result().map_err(|e| {
                    let message = format!("the hub couldn't keep which models the agent offers: {}", e.message);
                    ApiError::new(e.code, message)
                })
            }
            Err(e) => Err(e),
        };
        let _changing = lists.changing.lock().await;
        if !lists.asking_for(key, asked) {
            return;
        }
        let Some(was) = lists.held.lock().get(key).map(|held| held.list.borrow().clone()) else { return };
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
        lists.set(list.clone());
        self.notify(HubNotice::ModelList(list));
    }
}

#[cfg(test)]
impl Hub {
    pub(crate) async fn model_list_answered(&self, key: &ModelListKey, catalog: ModelCatalog) {
        let asked = self.model_list_asking(key).await;
        self.model_list_settled(key, asked, Ok(catalog)).await;
    }

    pub(crate) async fn model_list_asking(&self, key: &ModelListKey) -> Rev {
        let rev = self.blocking(Store::next_rev).await.unwrap();
        self.model_lists.set(ModelList { key: key.clone(), lookup: ModelLookup::Asking, rev });
        rev
    }

    pub(crate) async fn model_list_settled(&self, key: &ModelListKey, asked: Rev, catalog: Result<ModelCatalog, &str>) {
        let answer = catalog.map_err(|message| ApiError::new(ErrorCode::Unavailable, message));
        self.settle_model_list(key, asked, answer).await;
    }

    pub(crate) fn model_lookup_ending(&self, key: &ModelListKey) -> tokio::sync::oneshot::Sender<()> {
        let (end, ended) = tokio::sync::oneshot::channel::<()>();
        let work = async move { drop(ended.await) };
        let started = self.model_lists.lookups.start(JobKind::LookUpModels, key.clone(), LOOKUP, work, |_| async {});
        assert_eq!(started, Ok(()), "a lookup's job about {key}");
        end
    }

    pub(crate) fn model_list_held(&self, key: &ModelListKey) -> Option<ModelList> {
        self.model_lists.held.lock().get(key).map(|held| held.list.borrow().clone())
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::{AgentKind, Rev};

    use super::*;

    fn key(cli_version: Option<&str>) -> ModelListKey {
        let cli_version = cli_version.map(|v| serde_json::from_value(v.into()).unwrap());
        ModelListKey::Preflight {
            repository: None,
            agent: AgentKind::Codex,
            project: "r".into(),
            provider: "local".into(),
            account: None,
            cli_version,
        }
    }

    fn held(lists: &ModelLists, key: &ModelListKey, lookup: ModelLookup) {
        lists.set(ModelList { key: key.clone(), lookup, rev: Rev::new(1) });
    }

    #[tokio::test(start_paused = true)]
    async fn failed_refreshes_back_off_until_the_next_answer() {
        let lists = ModelLists::default();
        let key = ModelListKey::Direct {
            agent: AgentKind::Codex,
            service: protocol::model::ModelService::OpenAi,
            account: "plan".into(),
        };
        for minutes in [1, 2, 4, 8, 16, 32, 60, 60, 1] {
            if minutes == 1 {
                held(&lists, &key, ModelLookup::Answered);
            }
            held(&lists, &key, ModelLookup::Asking);
            held(&lists, &key, ModelLookup::Failed { message: "busy".into() });
            tokio::time::advance(Duration::from_mins(minutes).saturating_sub(Duration::from_secs(1))).await;
            assert!(matches!(lists.due(&key, false, true), Due::No(_)));
            assert_eq!(lists.due(&key, true, true), Due::Yes);
            tokio::time::advance(Duration::from_secs(1)).await;
            assert_eq!(lists.due(&key, false, true), Due::Yes);
            assert!(matches!(lists.due(&key, false, false), Due::No(_)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_agent_is_asked_for_a_list_it_hasnt_given_one_asked_for_again_or_an_old_one_of_the_machines_cli() {
        let (own, installed) = (key(None), key(Some("0.170.0")));
        let failed = ModelLookup::Failed { message: "logged out".into() };
        let asked = |lists: &ModelLists, key, again| matches!(lists.due(key, again, false), Due::Yes);

        let lists = ModelLists::default();
        let none = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, ModelLookup::Asking);
        let asking = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, failed.clone());
        let failing = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, ModelLookup::Answered);
        held(&lists, &installed, ModelLookup::Answered);
        let answered = (asked(&lists, &own, false), asked(&lists, &own, true));
        tokio::time::advance(ASK_AGAIN_AFTER).await;
        let old = (asked(&lists, &own, false), asked(&lists, &installed, false));
        let kept = ModelLists::default();
        let known = (kept.due(&installed, false, true), kept.due(&installed, true, true), kept.due(&own, false, true));

        assert_eq!(none, (true, true), "with no list");
        assert_eq!(asking, (false, false), "while asking already");
        assert_eq!(failing, (false, true), "once it failed");
        assert_eq!(answered, (false, true), "once it answered");
        assert_eq!(old, (true, false), "once its list is old, for its own CLI and one its provider installs");
        assert_eq!(known, (Due::Known, Due::Yes, Due::Yes), "with a catalog the cache file kept, and no list");
    }
}
