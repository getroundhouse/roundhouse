//! Worked out from what the chat last heard of its agent's requests and from how full its context is.

use protocol::event::EventBody;
use protocol::model::{CacheRequest, ConversationCache, PromptCache};

use super::expiration::{after, found_expired};
use crate::hub::{Hub, SessionCache, SessionContext, SessionKey};

/// The most a request's `sent_ms_ago` is taken to be, so a wrong number can't put when it was sent far back, and with
/// it how long the chat was idle before the next request.
const LONGEST_WAIT_MS: u64 = 10 * 60 * 1000;

/// What a chat's prompt cache holds, which its next request is compared with, as [`found_expired`] says.
pub(crate) struct ChatCache {
    held: Held,
    /// The agent makes a request every few seconds as it works, so clients hear of what the last one left once it
    /// stops.
    untold: bool,
}

enum Held {
    /// Nothing has said since the hub last forgot it, so the next request can't be told to have found it expired, and
    /// clients hear nothing of it until something says.
    NotKnown,
    /// It holds this, or none of the conversation.
    Known(Option<PromptCache>),
}

impl ChatCache {
    /// As the hub last told clients of it.
    pub(crate) fn told_of(hub: &Hub, chat: &SessionKey) -> Self {
        let told = hub.observation_value::<SessionCache>(chat);
        Self { held: told.map_or(Held::NotKnown, |told| Held::Known(told.held)), untold: false }
    }

    /// What the log is to say, if the request found the cache expired.
    pub(crate) fn asked(&mut self, request: &CacheRequest, now_ms: i64) -> Option<EventBody> {
        let previous = if let Held::Known(held) = &self.held { held.as_ref() } else { None };
        let waited_ms = i64::try_from(request.sent_ms_ago.min(LONGEST_WAIT_MS)).unwrap_or(0);
        let sent_at_ms = now_ms.saturating_sub(waited_ms);
        let expired = found_expired(previous, request, sent_at_ms);
        if let Some(cache) = after(previous, request, sent_at_ms) {
            self.holds(Some(cache));
        }
        expired
    }

    /// It holds none of the conversation, as after a compaction or a change of model or account.
    pub(crate) fn forgotten(&mut self) {
        self.holds(None);
    }

    fn holds(&mut self, cache: Option<PromptCache>) {
        self.held = Held::Known(cache);
        self.untold = true;
    }

    pub(crate) async fn tell(&mut self, hub: &Hub, chat: &SessionKey) {
        let Held::Known(held) = &self.held else { return };
        if !std::mem::take(&mut self.untold) {
            return;
        }
        let as_of_ms = held.as_ref().map_or_else(|| hub.now_ms(), |held| held.used_at_ms);
        let context = hub.observation_value::<SessionContext>(chat);
        let cache = ConversationCache::worked_out(held.clone(), context.as_ref());
        hub.observation_worked_out::<SessionCache>(chat.clone(), cache, as_of_ms).await;
    }
}

/// How full the context is decides whether the cache is worth telling the person of.
pub(crate) async fn context_changed(hub: &Hub, chat: &SessionKey) {
    let Some(told) = hub.observation_value::<SessionCache>(chat) else { return };
    let context = hub.observation_value::<SessionContext>(chat);
    let cache = ConversationCache::worked_out(told.held.clone(), context.as_ref());
    if cache != told {
        hub.observation_worked_out::<SessionCache>(chat.clone(), cache, hub.now_ms()).await;
    }
}
