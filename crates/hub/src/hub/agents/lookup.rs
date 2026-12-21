use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{AgentAccount, AgentKind, ModelListKey, ProviderName, Rev};
use protocol::worker::CLI_PREPARATION;
use tracing::warn;

use super::super::{Hub, observations};
use super::discovery::PreflightAnswer;
use super::ephemeral::EphemeralSlot;
use super::model_lists::LookupState;
use crate::jobs::{Ended, JobKind, Limits, NotStarted, step, uncut};
use crate::store::Store;

pub(super) const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(45).saturating_add(CLI_PREPARATION);

/// Allow time for a service to refuse a token and answer again after renewal. For a CLI lookup this also covers
/// starting an ephemeral Worker 7 instance, preflight's own limit, and destroying the instance on cleanup.
const LOOKUP: Limits = Limits { work: Duration::from_secs(60), after: Duration::from_secs(5) };
const PREFLIGHT_AFTER: Duration = Duration::from_secs(15);

pub(super) fn job(key: &ModelListKey) -> (JobKind, Limits) {
    match key {
        ModelListKey::Direct { .. } | ModelListKey::Static { .. } => (JobKind::LookUpModels, LOOKUP),
        ModelListKey::Preflight { .. } => {
            (JobKind::PreflightModels, Limits { work: LOOKUP.work + CLI_PREPARATION, after: PREFLIGHT_AFTER })
        }
    }
}

impl Hub {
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
        let (kind, limits) = job(&key);
        self.model_lists.lookups.start(kind, key, limits, work, after)
    }

    pub(super) async fn settle_model_list(
        &self,
        key: &ModelListKey,
        asked: Rev,
        answer: Result<PreflightAnswer, ApiError>,
    ) {
        // The records feed takes the observation lock first too. Publish the answer and its
        // status together so a reader can't see a new catalog with the previous lookup.
        let observations = self.holding_observations().await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        if !lists.asking_for(key, asked) {
            return;
        }
        let state = self.apply_preflight_answer(&observations, key, answer).await;
        let Some(was_rev) = lists.held.lock().get(key).map(|held| held.entry.borrow().rev) else {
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
                was_rev
            }
        };
        let legacy = lists.set(key.clone(), state, rev);
        self.notify(HubNotice::ModelList(legacy));
    }

    async fn apply_preflight_answer(
        &self,
        observations: &observations::Changing<'_>,
        key: &ModelListKey,
        answer: Result<PreflightAnswer, ApiError>,
    ) -> LookupState {
        let now = self.now_ms();
        match answer {
            Ok(PreflightAnswer::Found { catalog, account }) => {
                if let Err(e) = observations.read::<observations::ModelCatalog>(key.clone(), catalog, now).await {
                    let message = format!("the hub couldn't keep which models the agent offers: {}", e.message);
                    return LookupState::Failed(message);
                }
                if let ModelListKey::Preflight { agent, provider, account: None, .. } = key
                    && let Some(identity) = account.filter(|a| a.logged_in)
                {
                    self.remember_preflight_login(provider, *agent, identity, now).await;
                }
                LookupState::Answered
            }
            Ok(PreflightAnswer::NotLoggedIn) => {
                let ModelListKey::Preflight { agent, provider, account: None, .. } = key else {
                    return LookupState::Failed("the selected account is not signed in".into());
                };
                observations.forget_catalogs(|existing| existing == key).await;
                self.remember_preflight_login(provider, *agent, AgentAccount::default(), now).await;
                LookupState::Unavailable(self.not_logged_in_reason(*agent, provider))
            }
            Err(e) => LookupState::Failed(e.message),
        }
    }

    async fn remember_preflight_login(
        &self,
        provider: &ProviderName,
        agent: AgentKind,
        identity: AgentAccount,
        at: i64,
    ) {
        let provider = provider.clone();
        if let Err(error) =
            self.blocking(move |store| store.remember_provider_login(&provider, agent, &identity, at)).await
        {
            warn!(
                name: "preflight.machine_login_unrecorded",
                agent = agent.as_str(),
                error = error.message,
                "Couldn't record the ambient login reported by preflight"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::AgentKind;

    use super::super::tests::preflight_key;
    use super::*;

    #[test]
    fn only_cli_lookups_allow_time_for_installation() {
        let direct = ModelListKey::Direct {
            agent: AgentKind::Codex,
            service: protocol::model::ModelService::OpenAi,
            account: "plan".into(),
        };
        let (service, usual) = job(&direct);
        let (cli, first) = job(&preflight_key(None));
        let (_, pinned) = job(&preflight_key(Some("1.0.0")));
        assert_ne!(cli, service, "CLI downloads must leave slots for direct service requests");
        assert_eq!(usual.work, Duration::from_secs(60));
        assert!(first.work > usual.work);
        assert_eq!(first.work, pinned.work);
        assert!(first.after >= PREFLIGHT_AFTER);
    }
}
