use protocol::event::EventBody;
use protocol::model::{CacheRequest, PromptCache, RunId};

use super::super::{LiveSession, Origin};

/// The most a request's `sent_ms_ago` is taken to be, so a wrong number can't put when it was sent far back, and with
/// it how long the chat was idle before the next request.
const LONGEST_WAIT_MS: u64 = 10 * 60 * 1000;

impl LiveSession {
    /// Notes `request` as of `now_ms`, by the hub's clock. Only the current run speaks for the session. Whether it
    /// found the cache expired can't be told where what the cache held before isn't known.
    pub(in super::super) async fn note_cache(&self, run: RunId, request: CacheRequest, now_ms: i64) {
        let previous = {
            let state = self.state.lock();
            if state.agent.is_none_or(|agent| agent.run != run) {
                return;
            }
            state.prompt_cache.cache().cloned()
        };
        let waited_ms = i64::try_from(request.sent_ms_ago.min(LONGEST_WAIT_MS)).unwrap_or(0);
        let sent_at_ms = now_ms.saturating_sub(waited_ms);
        if let Some(expired) = found_expired(previous.as_ref(), &request, sent_at_ms) {
            self.record_or_log(Origin::Hub, expired).await;
        }
        let Some(cache) = after(previous.as_ref(), &request, sent_at_ms) else { return };
        self.cache_holds(Some(cache)).await;
    }
}

/// A request that wrote nothing leaves what it read lasting as long as it did, so with nothing before it, nothing can
/// be said.
pub(super) fn after(previous: Option<&PromptCache>, request: &CacheRequest, sent_at_ms: i64) -> Option<PromptCache> {
    let ttl = request.ttl.or(previous.map(|cache| cache.ttl))?;
    let model = request.model.clone().or_else(|| previous.and_then(|cache| cache.model.clone()));
    let tokens = request.read_tokens.saturating_add(request.written_tokens);
    Some(PromptCache { used_at_ms: sent_at_ms, ttl, model, tokens })
}

/// It's the first for a prompt, came after another to the same model, read less than half of what that one left, and
/// wrote more than it read: a cache that holds the conversation is read at least as far as the request before left it.
/// Not the first under another account than the record named, since moving forgets what was cached. *Unconfirmed:* a
/// change to the agent's tools, or to how it thinks, or a launch under a machine's own login of another account would
/// leave the cache unread too, and be taken for this.
pub(super) fn found_expired(
    previous: Option<&PromptCache>,
    request: &CacheRequest,
    sent_at_ms: i64,
) -> Option<EventBody> {
    let previous = previous.filter(|_| request.first_for_prompt)?;
    let same_model = match (&previous.model, &request.model) {
        (Some(before), Some(now)) => before == now,
        _ => true,
    };
    let unread = request.read_tokens < previous.tokens / 2 && request.written_tokens > request.read_tokens;
    (same_model && unread).then(|| EventBody::CacheExpired {
        idle_ms: u64::try_from(sent_at_ms.saturating_sub(previous.used_at_ms)).unwrap_or(0),
        read_tokens: request.read_tokens,
        written_tokens: request.written_tokens,
    })
}
