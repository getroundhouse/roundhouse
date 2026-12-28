use std::path::Path;

use protocol::model::{CacheRequest, CacheTtl, ContextUsage, ConversationCache, Observation, Observed, PromptCache};
use rusqlite::Connection;

use super::super::cache::{ChatCache, context_changed};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::hub::{Hub, SessionContext, SessionKey};
use crate::store::BEFORE_SESSION_CACHE_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::older::store_from_before;
use crate::store::tests::idle_session;

const WROTE_IT_ALL: CacheRequest = CacheRequest {
    sent_ms_ago: 0,
    ttl: Some(CacheTtl::OneHour),
    read_tokens: 0,
    written_tokens: 80_000,
    model: None,
    first_for_prompt: true,
};

fn chat() -> SessionKey {
    SessionKey { workspace_id: "w".into(), session_id: "s".into() }
}

async fn holds(hub: &Hub, used_tokens: u64) {
    let parts = Vec::new();
    let context = ContextUsage { used_tokens, max_tokens: 200_000, model_tokens: None, max_set_by: None, parts };
    hub.observation_read::<SessionContext>(chat(), context, 1).await.result().unwrap();
    context_changed(hub, &chat()).await;
}

async fn listed(hub: &Hub) -> Option<Observed<ConversationCache>> {
    let records = hub.records_list().await.unwrap();
    records.observations.into_iter().find_map(|observation| {
        let Observation::SessionCache { cache, .. } = observation else { return None };
        Some(cache)
    })
}

fn columns(dir: &Path) -> Vec<String> {
    let db = Connection::open(dir.join("hub.db")).unwrap();
    let mut statement = db.prepare("SELECT name FROM pragma_table_info('chats')").unwrap();
    statement.query_map([], OneValue::read).unwrap().map(Result::unwrap).collect()
}

/// A hub that starts again compares the next request with it too, so a prompt whose request wrote the conversation
/// again found the cache expired.
#[tokio::test]
async fn what_the_cache_holds_is_told_as_of_its_request_and_kept_across_a_restart_for_the_next_to_compare_with() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    holds(&hub, 60_000).await;
    assert_eq!(listed(&hub).await, None, "how full the context is says nothing of what the cache holds");

    let mut cache = ChatCache::told_of(&hub, &chat());
    assert_eq!(cache.asked(&CacheRequest { sent_ms_ago: 60_000, ..WROTE_IT_ALL }, 100_000), None);
    cache.tell(&hub, &chat()).await;

    let observed = listed(&hub).await;
    let held = PromptCache { used_at_ms: 40_000, ttl: CacheTtl::OneHour, model: None, tokens: 80_000 };
    let value = ConversationCache { held: Some(held.clone()), worth_telling: true };
    assert_eq!(observed, Some(Observed::AsOf { value, as_of_ms: 40_000 }), "as of when it was sent");
    holds(&hub, 20_000).await;
    let Some(Observed::AsOf { value, .. }) = listed(&hub).await else { panic!("not known") };
    assert_eq!(value, ConversationCache { held: Some(held), worth_telling: false }, "the context went down");
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());
    let expired = ChatCache::told_of(&again, &chat()).asked(&WROTE_IT_ALL, 200_000);

    assert!(expired.is_some(), "compared with what the hub before kept");
}

/// Nothing is carried out of the database, so the first request after can't be told to have found the cache expired.
#[tokio::test]
async fn a_session_from_before_opens_with_what_its_cache_holds_not_known() {
    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
    let held = PromptCache { used_at_ms: 5, ttl: CacheTtl::OneHour, model: None, tokens: 252_800 };
    let held = serde_json::to_string(&held).unwrap();
    let rows = format!(
        "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms,
                 title, prompt_cache, agent_session_id)
             VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0, 'Kept', '{held}', 's');"
    );
    drop(store_from_before(dir.path(), BEFORE_SESSION_CACHE_OBSERVED, &rows));

    let hub = hub_in_again(dir.path());

    assert!(!columns(dir.path()).iter().any(|column| column == "prompt_cache"), "the column kept");
    assert_eq!(listed(&hub).await, None, "not known");
    let expired = ChatCache::told_of(&hub, &chat()).asked(&WROTE_IT_ALL, 200_000);
    assert_eq!(expired, None, "nothing to compare with");
}
