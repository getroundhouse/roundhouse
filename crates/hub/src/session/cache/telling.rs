//! Worked out from what the session last heard of its agent's requests and from how full its context is.

use protocol::model::{ConversationCache, PromptCache, Session};

use super::super::LiveSession;
use crate::hub::{Hub, SessionCache, SessionContext, SessionKey};

/// What the cache holds, which the next request is compared with, as `found_expired` says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum CacheHeld {
    /// Nothing has said since the hub last forgot it, so the next request can't be told to have found it expired, and
    /// nothing is told of it until something says.
    #[default]
    NotKnown,
    /// It holds this, or none of the conversation.
    Known(Option<PromptCache>),
}

impl CacheHeld {
    pub(crate) fn cache(&self) -> Option<&PromptCache> {
        match self {
            CacheHeld::Known(held) => held.as_ref(),
            CacheHeld::NotKnown => None,
        }
    }

    pub(crate) fn told_of(hub: &Hub, session: &Session) -> Self {
        let of = SessionKey { workspace_id: session.workspace_id.clone(), session_id: session.id.clone() };
        hub.observation_value::<SessionCache>(&of).map_or(CacheHeld::NotKnown, |told| CacheHeld::Known(told.held))
    }
}

impl LiveSession {
    /// Told of unless the agent is working, since it makes a request every few seconds as it works, and the end of the
    /// turn tells of what the last one left.
    pub(in super::super) async fn cache_holds(&self, cache: Option<PromptCache>) {
        let _in_order = self.recording.lock().await;
        self.state.lock().prompt_cache = CacheHeld::Known(cache);
        self.tell_cache_unless_working().await;
    }

    /// The caller holds the lock events are recorded under.
    pub(in super::super) async fn tell_cache_unless_working(&self) {
        if !self.status().is_working() {
            self.tell_cache().await;
        }
    }

    /// Told of whatever the agent is doing, since what emptied it, such as another model or account, was the person's.
    pub(in super::super) async fn forget_cache(&self) {
        let _in_order = self.recording.lock().await;
        self.cache_forgotten().await;
    }

    /// Takes the prompt cache to hold nothing, and says so. The caller holds the lock events are recorded under.
    pub(in super::super) async fn cache_forgotten(&self) {
        self.state.lock().prompt_cache = CacheHeld::Known(None);
        self.tell_cache().await;
    }

    /// Nothing, while nothing is known of what the cache holds. The caller holds the lock events are recorded under, so
    /// what's told last is worked out from what's newest of both.
    pub(in super::super) async fn tell_cache(&self) {
        let Ok(hub) = self.hub() else { return };
        let CacheHeld::Known(held) = self.state.lock().prompt_cache.clone() else { return };
        let as_of_ms = held.as_ref().map_or_else(crate::store::now_ms, |held| held.used_at_ms);
        let context = hub.observation_value::<SessionContext>(&self.observed_as());
        self.told_cache(&hub, ConversationCache::worked_out(held, context.as_ref()), as_of_ms).await;
    }

    /// Nothing, while nothing is known of what it holds.
    pub(in super::super) async fn tell_cache_worth_telling(&self) {
        let Ok(hub) = self.hub() else { return };
        let _in_order = self.recording.lock().await;
        let of = self.observed_as();
        let Some(told) = hub.observation_value::<SessionCache>(&of) else { return };
        let context = hub.observation_value::<SessionContext>(&of);
        let cache = ConversationCache::worked_out(told.held.clone(), context.as_ref());
        if cache != told {
            self.told_cache(&hub, cache, crate::store::now_ms()).await;
        }
    }

    async fn told_cache(&self, hub: &Hub, cache: ConversationCache, as_of_ms: i64) {
        hub.observation_worked_out::<SessionCache>(self.observed_as(), cache, as_of_ms).await;
    }
}
