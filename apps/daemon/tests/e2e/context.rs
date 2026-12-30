#![cfg(test)]

use client_core::Connection;
use protocol::client::related_records::Snapshot;
use protocol::client::transcripts::TranscriptsClient;
use protocol::event::EventBody;
use protocol::model::{ChatId, ContextPart, ContextPartKind, ContextUsage, MaxSetBy, Observation, Observed};
use rrpc::Apply as _;

use crate::accounts::wait_for_adas_week;
use crate::support::{TestDaemon, known, related_records, wait_until};

/// Its settings make the context a fifth of what its model holds, which only a turn's end says.
pub(crate) fn after_prompts(prompts: u64) -> ContextUsage {
    let part = |name: &str, tokens, kind| ContextPart { name: name.to_string(), tokens, kind };
    let messages = prompts * 1_000;
    ContextUsage {
        used_tokens: 15_000 + messages,
        max_tokens: 200_000,
        model_tokens: Some(1_000_000),
        max_set_by: Some(MaxSetBy::Settings),
        parts: vec![
            part("System prompt", 3_000, ContextPartKind::Used),
            part("System tools", 12_000, ContextPartKind::Used),
            part("System tools (deferred)", 19_000, ContextPartKind::Deferred),
            part("Messages", messages, ContextPartKind::Used),
            part("Autocompact buffer", 33_000, ContextPartKind::Buffer),
            part("Free space", 152_000 - messages, ContextPartKind::Free),
        ],
    }
}

pub(crate) fn wait_for_context(client: &Connection, chat: &ChatId, context: &ContextUsage) {
    wait_until("the chat's context usage", || {
        related_records(client, chat).observations.into_iter().map(Observation::from).any(|reading| {
            matches!(reading, Observation::ChatContext {context: ref current,..} if known(current) == Some(context))
        })
    });
}

fn as_of(records: &Snapshot) -> Option<ContextUsage> {
    records.observations.iter().cloned().map(Observation::from).find_map(|reading| match reading {
        Observation::ChatContext { context: Observed::AsOf { value, .. }, .. } => Some(value),
        _ => None,
    })
}

#[test]
fn a_subscriber_sees_the_context_usage_after_each_turn() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let (mut records, mut updates) =
        client.snapshot(|api: TranscriptsClient| api.related(chat.id.clone()).watch()).unwrap().into_parts();

    for (turn, prompt) in [(1, "say:hello"), (2, "say:more")] {
        crate::support::prompt_and_wait(&client, &chat.id, prompt);
        let expected = after_prompts(turn);
        test_hub::block_on(waiting::task::for_signal("the new context usage", async {
            while as_of(&records).as_ref() != Some(&expected) {
                match updates.next().await.unwrap() {
                    rrpc::Update::Replace(new) => records = new,
                    rrpc::Update::Value(change) => records.apply(change, updates.through()).unwrap(),
                    rrpc::Update::Progress => {}
                }
            }
        }));
    }
}

#[test]
fn how_full_the_context_is_and_the_accounts_limits_stay_out_of_the_log_and_the_limits_reach_the_account() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);

    crate::support::prompt_and_wait(&client, &chat.id, "say:hello");
    wait_for_context(&client, &chat.id, &after_prompts(1));
    // What the agent heard of its account's limits goes on the account's record, where a client reads it.
    wait_for_adas_week(&client, &chat.id);

    // The record says how full the context is, and the log has nothing of it: it answers the worker's own question,
    // and the answer also lists the user's skills by path.
    let events = daemon.events(&chat.id);
    assert!(events.iter().all(|e| !e.raw.as_deref().unwrap_or_default().contains("get_context_usage")));
    assert!(events.iter().all(|e| !e.raw.as_deref().unwrap_or_default().contains("skillFrontmatter")));
    // Nor of the limits, which the agent says in a report, outside the log, though its CLI said them in a line.
    assert!(events.iter().all(|e| !matches!(e.body, EventBody::AgentLimits { .. })), "{events:?}");
    assert!(events.iter().all(|e| !e.raw.as_deref().unwrap_or_default().contains("rate_limit_event")));
}
