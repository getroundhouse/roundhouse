//! The next request is compared with what the cache holds to find whether it found the cache expired.

use std::path::Path;
use std::sync::Arc;

use protocol::capability::{Capabilities, Claimed, Report, context};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{
    CacheRequest, CacheTtl, ContextUsage, ConversationCache, ModelName, Observation, Observed, PromptCache,
    RunCapabilities, RunId, Seq, SessionStatus,
};
use rusqlite::Connection;

use super::super::{Item, LiveSession};
use crate::hub::Hub;
use crate::hub::tests::{carried_on, flushed, hub_in, hub_in_again, stand_in_worker, store_of};
use crate::store::BEFORE_SESSION_CACHE_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::older::store_from_before;
use crate::store::tests::idle_session;

const RUN: RunId = RunId::new(1);

fn chat(hub: &Arc<Hub>) -> Arc<LiveSession> {
    let link = stand_in_worker(hub);
    let live = carried_on(hub, &link, RUN);
    let mut claims = Capabilities::default();
    claims.context.usage = Some(Claimed {});
    claims.context.cache = Some(context::Cache { kind: context::CacheKind::Marked { ttls: vec![CacheTtl::OneHour] } });
    live.state.lock().capabilities = Some(RunCapabilities::new(RUN, claims));
    live
}

fn request(read_tokens: u64, written_tokens: u64) -> CacheRequest {
    CacheRequest {
        sent_ms_ago: 0,
        ttl: Some(CacheTtl::OneHour),
        read_tokens,
        written_tokens,
        model: None,
        first_for_prompt: true,
    }
}

async fn says(live: &LiveSession, report: Report) {
    live.send_item(Item::Report { run: RUN, report, seq: None, timing: None }).await;
    flushed(live).await;
}

fn context(used_tokens: u64) -> ContextUsage {
    ContextUsage { used_tokens, max_tokens: 200_000, model_tokens: None, max_set_by: None, parts: Vec::new() }
}

async fn listed(hub: &Hub) -> Option<Observed<ConversationCache>> {
    let records = hub.records_list().await.unwrap();
    records.observations.into_iter().find_map(|observation| {
        let Observation::SessionCache { cache, .. } = observation else { return None };
        Some(cache)
    })
}

async fn held(hub: &Hub) -> Option<PromptCache> {
    let Some(Observed::AsOf { value, .. }) = listed(hub).await else { panic!("nothing told of the cache") };
    value.held
}

async fn the_agent_says(live: &LiveSession, body: EventBody) {
    live.send_item(Item::Event {
        run: RUN,
        body: Box::new(body),
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    })
    .await;
    flushed(live).await;
}

fn found_expired(hub: &Hub) -> bool {
    let events = store_of(hub).read_events(&"s".into(), Seq::FIRST, 1000, u64::MAX, false).unwrap();
    events.iter().any(|event| matches!(event.body, EventBody::CacheExpired { .. }))
}

fn columns(dir: &Path) -> Vec<String> {
    let db = Connection::open(dir.join("hub.db")).unwrap();
    let mut statement = db.prepare("SELECT name FROM pragma_table_info('sessions')").unwrap();
    statement.query_map([], OneValue::read).unwrap().map(Result::unwrap).collect()
}

/// A hub that starts again compares the next request with it too, so a prompt whose request wrote the conversation
/// again found the cache expired.
#[tokio::test]
async fn what_the_cache_holds_is_told_as_of_its_request_and_kept_across_a_restart_for_the_next_to_compare_with() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = chat(&hub);
    says(&live, Report::Context { context: context(60_000) }).await;
    assert_eq!(listed(&hub).await, None, "how full the context is says nothing of what the cache holds");

    says(&live, Report::Cache { request: request(0, 80_000) }).await;

    let observed = listed(&hub).await;
    let Some(Observed::AsOf { value: ConversationCache { held: Some(held), worth_telling: true }, as_of_ms }) =
        observed
    else {
        panic!("{observed:?}")
    };
    assert_eq!((held.tokens, as_of_ms), (80_000, held.used_at_ms), "as of its request");
    says(&live, Report::Context { context: context(20_000) }).await;
    let Some(Observed::AsOf { value, .. }) = listed(&hub).await else { panic!("not known") };
    assert_eq!(value, ConversationCache { held: Some(held), worth_telling: false }, "the context went down");
    hub.observations_written().await;
    drop((live, hub));

    let again = hub_in_again(dir.path());
    let live = chat(&again);
    says(&live, Report::Cache { request: request(0, 80_000) }).await;

    assert!(found_expired(&again), "compared with what the hub before kept");
}

/// The agent makes a request every few seconds while it works, so what the cache holds is told of only as the turn
/// ends. The request was sent as long before the hub heard of it as the model took to start answering.
#[tokio::test]
async fn a_request_while_the_agent_works_is_told_of_as_the_turn_ends_as_of_when_it_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = chat(&hub);
    live.state.lock().progress.status = SessionStatus::Running;
    let model = Some(ModelName::named("opus"));
    let sent_a_minute_before = CacheRequest { sent_ms_ago: 60_000, model: model.clone(), ..request(0, 80_000) };

    let before = hub.now_ms();
    says(&live, Report::Cache { request: sent_a_minute_before }).await;
    let after = hub.now_ms();
    let meanwhile = listed(&hub).await;
    the_agent_says(&live, turn_ended(TurnOutcome::Success)).await;

    assert_eq!(meanwhile, None, "not while the agent works");
    let held = held(&hub).await.expect("told of as the turn ends");
    assert_eq!((held.ttl, held.model), (CacheTtl::OneHour, model));
    let used_at_ms = held.used_at_ms;
    assert!((before - 60_000..=after - 60_000).contains(&used_at_ms), "a minute before {before}: {used_at_ms}");
}

/// What the cache held is no longer the conversation, and the next request writes the summary.
#[tokio::test]
async fn a_compacted_chats_cache_holds_none_of_its_conversation_and_a_later_request_fills_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = chat(&hub);
    says(&live, Report::Cache { request: request(0, 80_000) }).await;
    let before = held(&hub).await;
    let compacted = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: None,
        after_tokens: None,
        took_ms: None,
        summary: None,
    };

    the_agent_says(&live, EventBody::AgentCompacted { asked: None, keeping: None, outcome: compacted }).await;
    let after = held(&hub).await;
    says(&live, Report::Cache { request: request(0, 3_000) }).await;

    assert_eq!(before.map(|held| held.tokens), Some(80_000));
    assert_eq!(after, None, "the compaction left nothing of the conversation cached");
    assert_eq!(held(&hub).await.map(|held| held.tokens), Some(3_000), "the next request fills it again");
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
    let live = chat(&hub);
    says(&live, Report::Cache { request: request(0, 80_000) }).await;
    assert!(!found_expired(&hub), "nothing to compare with");
    assert!(listed(&hub).await.is_some(), "known from the request");
}
