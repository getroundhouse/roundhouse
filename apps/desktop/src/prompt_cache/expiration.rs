use client_core::SelectedChat;
use client_core::prompt_cache::cache_worth_telling;
use client_core::records::Snapshot;
use gpui_kit::{
    Div, ElementId, Hsla, InteractiveElement as _, ParentElement as _, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use look::{CacheMark, Tooltipped as _};
use protocol::client::chat_lists::{ChatRow, Expiration};
use protocol::model::{CacheState, PromptCache};

/// A Mac's timers don't count the time it sleeps, so one set for later than this could leave a clock showing for as
/// long after waking as the Mac slept.
pub(super) const LONGEST_WAIT_MS: i64 = 5 * 60 * 1000;

pub(crate) fn expiring_in_ms(chat: &ChatRow, now_ms: i64) -> Option<i64> {
    soonest_expiring(chat.expiration.as_slice(), now_ms)
}

pub(crate) fn clock(id: impl Into<ElementId>, left_ms: i64, color: Hsla, window: &Window) -> Stateful<Div> {
    let said = look::expires_in(left_ms);
    div()
        .id(id)
        .flex_none()
        .aria_label(said.clone())
        .says(said, window)
        .child(look::cache_mark(CacheMark::Clock, color))
}

pub(crate) fn soonest_expiring(expirations: &[Expiration], now_ms: i64) -> Option<i64> {
    expirations
        .iter()
        .filter(|cache| cache.warns_at_ms().is_some_and(|warn| warn <= now_ms && now_ms < cache.at_ms))
        .map(|cache| cache.at_ms.saturating_sub(now_ms))
        .min()
}

/// The line saying the chat's prompt cache expired, with what the next prompt writes again, which is what the context
/// holds.
pub(crate) fn expired_line(records: &Snapshot, chat: &SelectedChat, now_ms: i64) -> Option<String> {
    let cache = worth_telling(records, chat)?;
    let CacheState::Expired { .. } = cache.state(now_ms)? else { return None };
    let tokens = records.context(&chat.id)?.used_tokens;
    Some(format!(
        "Cache expired {} · this prompt writes {} tokens again",
        look::ago(cache.expires_at_ms()?, now_ms),
        written_counts::shortened(tokens)
    ))
}

/// Each model has its own cache. Once it has expired, switching costs no more than staying.
pub(crate) fn switching_note(records: &Snapshot, chat: &SelectedChat, now_ms: i64) -> Option<String> {
    let cache = worth_telling(records, chat)?;
    let (CacheState::Warm { .. } | CacheState::Expiring { .. }) = cache.state(now_ms)? else { return None };
    let tokens = records.context(&chat.id)?.used_tokens;
    Some(format!("Switching writes this chat's {} tokens to the cache again", written_counts::shortened(tokens)))
}

/// Wake when the next warning appears or a visible countdown changes.
pub(crate) fn next_change_in_ms<'a>(expirations: impl IntoIterator<Item = &'a Expiration>, now_ms: i64) -> Option<i64> {
    let each = expirations.into_iter().filter_map(|cache| {
        let warning = cache.warns_at_ms()?;
        if warning > now_ms {
            Some(warning.saturating_sub(now_ms))
        } else if cache.at_ms > now_ms {
            look::next_minute_in_ms(cache.at_ms.saturating_sub(now_ms))
        } else {
            None
        }
    });
    each.min().map(capped)
}

/// How long until the composer's line about the chat's cache changes: once its cache expires, and from then on as
/// what [`look::ago`] says of when it did changes.
pub(crate) fn composer_line_changes_in_ms(records: &Snapshot, chat: &SelectedChat, now_ms: i64) -> Option<i64> {
    let cache = worth_telling(records, chat)?;
    let expires_at_ms = cache.expires_at_ms()?;
    let wait_ms = match cache.state(now_ms)? {
        CacheState::Warm { left_ms } | CacheState::Expiring { left_ms } => left_ms,
        CacheState::Expired { .. } => look::changes_in_ms(expires_at_ms, now_ms),
    };
    Some(capped(wait_ms))
}

fn worth_telling<'a>(records: &'a Snapshot, chat: &'a SelectedChat) -> Option<&'a PromptCache> {
    cache_worth_telling(&chat.controls, &chat.meta, records.conversation_cache(&chat.id))
}

/// The wait, capped, and at least a millisecond, so a change due now is drawn once rather than over and over.
fn capped(wait_ms: i64) -> i64 {
    wait_ms.clamp(1, LONGEST_WAIT_MS)
}
