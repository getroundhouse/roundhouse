use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ModelList, ModelListKey, ModelLookup, RecordKey, RepoOrigin, Rev};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use tracing::warn;

use super::super::{Hub, observations};
use crate::jobs::{Ended, JobKind, Jobs, Limits, NotStarted, step, uncut};
use crate::store::Store;

/// How old a list from the machine's own CLI gets before the next need of it asks the agent again, in the background,
/// since whoever looks after that machine can update the CLI at any time, and nothing tells the hub. *Unconfirmed.*
const ASK_AGAIN_AFTER: Duration = Duration::from_hours(1);

/// Its work is past the preflight's own limit and the grace its process has to end, so the preflight ends its process
/// itself, and this bounds the provider's answer to `OpenPreflight` before it.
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
    answered_at: Option<Instant>,
}

#[derive(Clone)]
pub(super) struct Lookup {
    pub(super) key: ModelListKey,
    pub(super) origin: RepoOrigin,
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
    pub(crate) async fn seed(&self, list: ModelList, answered: bool) -> ModelList {
        let _changing = self.changing.lock().await;
        self.set(list.clone(), answered);
        list
    }

    /// `known` says the hub knows a catalog there, as the cache file can keep one that no list held now has.
    fn due(&self, key: &ModelListKey, again: bool, known: bool) -> Due {
        let held = self.held.lock();
        let Some(held) = held.get(key) else {
            // Of a CLI a provider installed, whose version says what it offers, so it needn't be asked again.
            return if known && key.cli_version.is_some() && !again { Due::Known } else { Due::Yes };
        };
        let list = held.list.borrow().clone();
        let old = key.cli_version.is_none() && held.answered_at.is_none_or(|at| at.elapsed() >= ASK_AGAIN_AFTER);
        let due = match &list.lookup {
            ModelLookup::Asking => false,
            _ if again => true,
            ModelLookup::Failed { .. } => false,
            ModelLookup::Answered | ModelLookup::Unknown => old,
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

    fn set(&self, list: ModelList, answered: bool) {
        let mut held = self.held.lock();
        let now = answered.then(Instant::now);
        if let Some(held) = held.get_mut(&list.key) {
            held.answered_at = now.or(held.answered_at);
            held.list.send_replace(list);
        } else {
            held.insert(list.key.clone(), Held { list: watch::Sender::new(list), answered_at: now });
        }
    }
}

#[derive(Debug, PartialEq)]
enum Due {
    No(Box<ModelList>),
    Known,
    Yes,
}

impl Hub {
    /// A list that failed is asked again only when asked to, so a client's Retry does it rather than every read.
    pub(super) async fn ensure_model_list(
        self: &Arc<Self>,
        lookup: Lookup,
        again: bool,
    ) -> Result<ModelList, ApiError> {
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let known = self.observations.keeps::<observations::ModelCatalog>(&lookup.key);
        let due = lists.due(&lookup.key, again, known);
        if let Due::No(list) = due {
            return Ok(*list);
        }
        let rev = self.blocking(Store::next_rev).await?;
        let key = lookup.key.clone();
        if let Due::Known = due {
            let list = ModelList { key, lookup: ModelLookup::Answered, rev };
            lists.set(list.clone(), false);
            self.notify(HubNotice::ModelList(list.clone()));
            return Ok(list);
        }
        // Held before the lookup starts, so its answer, however soon it lands, finds the list it's for.
        let asking = ModelList { key: key.clone(), lookup: ModelLookup::Asking, rev };
        lists.set(asking.clone(), false);
        let list = match self.start_lookup(lookup, rev) {
            Ok(()) => asking,
            Err(not) => {
                let message = match not {
                    NotStarted::KeyBusy | NotStarted::KindBusy => {
                        "the hub is asking agents about as many places as it can at once, so try again in a moment"
                    }
                    NotStarted::Stopped => "the hub is stopping",
                };
                let failed = ModelList { key, lookup: ModelLookup::Failed { message: message.into() }, rev };
                lists.set(failed.clone(), false);
                failed
            }
        };
        self.notify(HubNotice::ModelList(list.clone()));
        Ok(list)
    }

    /// One that failed with no catalog is asked for again, since a client with no Retry, such as the command line,
    /// would otherwise be refused until another asked. One the cache file kept serves at once, while the agent is asked
    /// again.
    pub(super) async fn model_catalog(self: &Arc<Self>, lookup: Lookup) -> Result<ModelCatalog, ApiError> {
        let key = lookup.key.clone();
        let known = self.observations.value_of::<observations::ModelCatalog>(&key);
        let held = self.model_lists.held.lock().get(&key).map(|held| held.list.borrow().lookup.clone());
        let failed_with_none = matches!(held, Some(ModelLookup::Failed { .. })) && known.is_none();
        self.ensure_model_list(lookup, failed_with_none).await?;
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

    fn start_lookup(self: &Arc<Self>, lookup: Lookup, asked: Rev) -> Result<(), NotStarted> {
        let key = lookup.key.clone();
        let hub = Arc::clone(self);
        let work = async move {
            step("asking the agent which models it offers");
            let answer = hub.look_up_models(&lookup).await;
            uncut(async move { hub.settle_model_list(&lookup.key, asked, answer).await }).await;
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
        let answered = answer.is_ok();
        let list = match answer {
            Ok(()) => ModelList { lookup: ModelLookup::Answered, rev, ..was },
            Err(e) => ModelList { lookup: ModelLookup::Failed { message: e.message }, rev, ..was },
        };
        lists.set(list.clone(), answered);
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
        self.model_lists.set(ModelList { key: key.clone(), lookup: ModelLookup::Asking, rev }, false);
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
        ModelListKey {
            repository: None,
            agent: AgentKind::Codex,
            project: "r".into(),
            provider: "local".into(),
            account: None,
            cli_version,
        }
    }

    fn held(lists: &ModelLists, key: &ModelListKey, lookup: ModelLookup, answered: bool) {
        lists.set(ModelList { key: key.clone(), lookup, rev: Rev::new(1) }, answered);
    }

    #[tokio::test(start_paused = true)]
    async fn the_agent_is_asked_for_a_list_it_hasnt_given_one_asked_for_again_or_an_old_one_of_the_machines_cli() {
        let (own, installed) = (key(None), key(Some("0.170.0")));
        let failed = ModelLookup::Failed { message: "logged out".into() };
        let asked = |lists: &ModelLists, key, again| matches!(lists.due(key, again, false), Due::Yes);

        let lists = ModelLists::default();
        let none = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, ModelLookup::Asking, false);
        let asking = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, failed.clone(), false);
        let failing = (asked(&lists, &own, false), asked(&lists, &own, true));
        held(&lists, &own, ModelLookup::Answered, true);
        held(&lists, &installed, ModelLookup::Answered, true);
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
