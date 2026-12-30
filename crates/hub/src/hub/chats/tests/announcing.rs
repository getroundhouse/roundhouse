use protocol::capability::Report;
use protocol::event::{CompactedBy, CompactionOutcome, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{CacheRequest, CacheTtl, ContextUsage};
use protocol::prompt::Prompt;

use crate::hub::stand_in_workers::{
    TIMEOUT, cache_held, hub_with_stand_in_workers, sends, the_agent_reports, the_agent_says,
};
use crate::hub::{ChatContext, ChatKey};
use crate::store::View;

/// The agent makes a request every few seconds while it works, so what the cache holds is told of only as the turn
/// ends. A compaction leaves none of the conversation in it.
#[tokio::test]
async fn what_an_agents_cache_holds_is_told_as_its_turn_ends_and_forgotten_on_a_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let chat = "s".into();
    let prompt = sends(&hub, &chat, Prompt::new("hello")).await;
    the_agent_says(&hub, &asked, &chat, [EventBody::PromptTaken { prompt }]).await;
    let request = CacheRequest {
        sent_ms_ago: 0,
        ttl: Some(CacheTtl::OneHour),
        read_tokens: 0,
        written_tokens: 80_000,
        model: None,
        first_for_prompt: true,
    };

    the_agent_reports(&hub, &asked, &chat, Report::Cache { request }).await;
    let meanwhile = cache_held(&hub, &chat);
    the_agent_says(&hub, &asked, &chat, [turn_ended(TurnOutcome::Success)]).await;
    let ended = || cache_held(&hub, &chat).map(|held| held.tokens) == Some(80_000);
    waiting::task::until(TIMEOUT, "the cache to be told of", ended).await;
    let outcome = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: None,
        after_tokens: None,
        took_ms: None,
        summary: None,
    };
    the_agent_says(&hub, &asked, &chat, [EventBody::AgentCompacted { asked: None, keeping: None, outcome }]).await;

    assert_eq!(meanwhile, None, "not while the agent works");
    waiting::task::until(TIMEOUT, "the cache to be forgotten", || cache_held(&hub, &chat).is_none()).await;
}

#[tokio::test]
async fn a_context_report_reaches_its_reader_without_refreshing_chat_or_workspace_rows() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let chat = ChatKey { workspace_id: "w".into(), chat_id: "s".into() };
    let id = &chat.chat_id;
    let prompt = sends(&hub, id, Prompt::new("hello")).await;
    the_agent_says(&hub, &asked, id, [EventBody::PromptTaken { prompt }]).await;
    let index = hub.store().watch_index();
    let directory = index.waiting();
    let picker = hub.store().watch(View::Chats(chat.workspace_id.clone()));
    let chat_signal = hub.store().watch(View::Controls(id.clone()));
    let context = ContextUsage {
        used_tokens: 80_000,
        max_tokens: 200_000,
        model_tokens: None,
        max_set_by: None,
        parts: Vec::new(),
    };
    the_agent_reports(&hub, &asked, id, Report::Context { context: context.clone() }).await;
    assert_eq!(hub.observation_value::<ChatContext>(&chat), Some(context));
    for reader in [&directory, &picker, &chat_signal] {
        assert!(!reader.has_changed().unwrap());
    }
    the_agent_says(&hub, &asked, id, [turn_ended(TurnOutcome::Success)]).await;
    for reader in [&directory, &picker, &chat_signal] {
        assert!(reader.has_changed().unwrap());
    }
}
