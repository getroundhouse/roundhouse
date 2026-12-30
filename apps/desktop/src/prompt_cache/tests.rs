use std::sync::Arc;

use client_core::SelectedChat;
use client_core::records::{HubRecords, Snapshot};
use protocol::client::chat_controls::ChatStatus;
use protocol::client::chat_lists::{ChatRow, Expiration};
use protocol::fixtures::{chat_meta, chat_row, observed, open_chat};
use protocol::model::{CacheTtl, ContextUsage, ConversationCache, Observation, PromptCache, Records};

use super::*;

const MINUTE_MS: i64 = 60_000;
const SENT_MS: i64 = 1_793_541_600_000;

fn selected(id: &str) -> SelectedChat {
    SelectedChat { controls: Arc::new(open_chat(id)), meta: Arc::new(chat_meta(id)) }
}

fn hour() -> Expiration {
    Expiration { at_ms: after(60), ttl: CacheTtl::OneHour }
}

/// The chat's context and cache as the agent's newest request left them, sent at `sent_ms` with a 1h cache.
fn cache(id: &str, used_tokens: u64, sent_ms: i64) -> Vec<Observation> {
    let context =
        ContextUsage { used_tokens, max_tokens: 1_000_000, model_tokens: None, max_set_by: None, parts: Vec::new() };
    let held = PromptCache { used_at_ms: sent_ms, ttl: CacheTtl::OneHour, model: None, tokens: 313_500 };
    let cache = ConversationCache::worked_out(Some(held), Some(&context));
    vec![observed::context(id, context), observed::cache(id, cache)]
}

fn holding(caches: &[Vec<Observation>]) -> Snapshot {
    let mut held = HubRecords::default();
    held.apply_list(Records { observations: caches.concat(), ..Records::default() });
    held.snapshot()
}

fn after(minutes: i64) -> i64 {
    SENT_MS + minutes * MINUTE_MS
}

#[test]
fn a_tab_warns_only_about_an_expiring_cache() {
    let big = ChatRow { expiration: Some(hour()), ..chat_row("a") };

    assert_eq!(expiring_in_ms(&big, after(44)), None, "warm");
    assert_eq!(expiring_in_ms(&big, after(51)), Some(9 * MINUTE_MS));
    assert_eq!(look::expires_in(9 * MINUTE_MS), "Cache expires in 9 min");
    assert_eq!(expiring_in_ms(&big, after(60)), None, "expired");
    assert_eq!(expiring_in_ms(&chat_row("b"), after(51)), None);
}

#[test]
fn a_small_chat_or_one_whose_agent_works_says_nothing_of_its_cache() {
    let small = selected("a");
    let mut working = selected("b");
    Arc::make_mut(&mut working.controls).activity.status = ChatStatus::Working;
    let mut closed = selected("c");
    Arc::make_mut(&mut closed.meta).closed_at_ms = Some(1);
    let caches = [cache("a", 9_000, SENT_MS), cache("b", 313_500, SENT_MS), cache("c", 313_500, SENT_MS)];
    let records = holding(&caches);

    for chat in [small, working, closed] {
        assert_eq!(switching_note(&records, &chat, after(51)), None);
        assert_eq!(expired_line(&records, &chat, after(72)), None);
    }
}

#[test]
fn each_clock_takes_over_when_its_cache_warns_or_an_earlier_one_expires() {
    let short = Expiration { at_ms: after(55), ttl: CacheTtl::FiveMinutes };
    let caches = [hour(), short];

    assert_eq!(soonest_expiring(&caches, after(51)), Some(9 * MINUTE_MS));
    assert_eq!(soonest_expiring(&caches, after(53)), Some(2 * MINUTE_MS));
    assert_eq!(soonest_expiring(&caches, after(55)), Some(5 * MINUTE_MS));
    assert_eq!(soonest_expiring(&caches, after(60)), None);
    assert_eq!(next_change_in_ms(&[short], after(52)), Some(MINUTE_MS));
}

#[test]
fn once_it_has_expired_the_composer_says_when_and_what_the_next_prompt_writes_again() {
    let big = selected("a");
    let records = holding(&[cache("a", 313_500, SENT_MS)]);

    assert_eq!(expired_line(&records, &big, after(59)), None);
    assert_eq!(
        expired_line(&records, &big, after(72)).as_deref(),
        Some("Cache expired 12m ago · this prompt writes 313k tokens again")
    );
}

#[test]
fn the_picker_says_what_switching_costs_only_while_the_cache_is_warm() {
    let big = selected("a");
    let records = holding(&[cache("a", 313_500, SENT_MS)]);

    assert_eq!(
        switching_note(&records, &big, after(10)).as_deref(),
        Some("Switching writes this chat's 313k tokens to the cache again")
    );
    assert!(switching_note(&records, &big, after(51)).is_some(), "about to expire, but still warm");
    assert_eq!(switching_note(&records, &big, after(61)), None);
}

#[test]
fn the_window_is_drawn_again_when_what_is_said_changes_and_not_before() {
    let next = |now_ms| next_change_in_ms(&[hour()], now_ms);

    assert_eq!(next(after(44)), Some(MINUTE_MS), "warm, until it's about to expire");
    assert_eq!(next(after(50) + 1_000), Some(MINUTE_MS - 1_000), "as each minute goes");
    assert_eq!(next(after(61)), None, "expired");
    assert_eq!(next_change_in_ms(&[], after(40)), None);
    assert_eq!(next(after(10)), Some(LONGEST_WAIT_MS), "a sleeping Mac stops its timers");
}

#[test]
fn the_line_above_the_composer_changes_once_the_cache_expires_and_as_how_long_ago_it_did_changes() {
    let (big, small) = (selected("a"), selected("c"));
    let records = holding(&[cache("a", 313_500, SENT_MS), cache("c", 9_000, SENT_MS)]);
    let next = |now_ms| composer_line_changes_in_ms(&records, &big, now_ms);

    assert_eq!(next(after(58)), Some(2 * MINUTE_MS), "until it shows");
    assert_eq!(next(after(61) + 1_000), Some(MINUTE_MS - 1_000), "as each minute goes");
    assert_eq!(next(after(60 + 125)), Some(LONGEST_WAIT_MS), "then by the hour, looked at every few minutes");
    assert_eq!(composer_line_changes_in_ms(&records, &small, after(61)), None, "a small chat shows no line");
}
