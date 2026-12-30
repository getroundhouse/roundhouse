#![cfg(test)]

use protocol::event::{CompactedBy, CompactionOutcome, EventBody};

use crate::support::{TestDaemon, wait_until};

#[test]
fn a_compaction_asked_for_is_recorded_and_answered_and_its_turn_says_it_was_only_that() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    crate::support::prompt_and_wait(&client, &chat.id, "say:hello");

    client
        .send(|api: protocol::client::prompts::PromptsClient| {
            api.compact(chat.id.clone(), client_core::new_message_id(), Some("Keep the greeting".into()))
        })
        .wait()
        .unwrap()
        .unwrap();

    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    let asked = events
        .iter()
        .find(|e| matches!(&e.body, EventBody::CompactionAsked { keeping: Some(k), .. } if k == "Keep the greeting"))
        .map(|e| e.seq)
        .expect("the request, recorded");
    assert!(events.iter().any(|e| matches!(e.body, EventBody::PromptTaken { prompt } if prompt == asked)));
    let compacted = events.iter().find_map(|e| match &e.body {
        EventBody::AgentCompacted { asked: Some(named), keeping, outcome } if *named == asked => {
            Some((keeping.clone(), outcome.clone()))
        }
        _ => None,
    });
    let (keeping, outcome) = compacted.expect("the compaction, naming the request");
    assert_eq!(keeping.as_deref(), Some("Keep the greeting"));
    let CompactionOutcome::Compacted { by, summary, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!(by, CompactedBy::Asked);
    assert!(summary.is_some_and(|summary| summary.contains("Keep the greeting")), "the agent was told what to keep");
    let ends: Vec<_> = events
        .iter()
        .filter_map(|e| match e.body {
            EventBody::TurnEnded { only_compacted, .. } => Some(only_compacted),
            _ => None,
        })
        .collect();
    let kinds: Vec<_> = events.iter().map(|e| e.body.kind()).collect();
    assert_eq!(ends, [false, true], "{kinds:?}");
    wait_until("the agent to be idle", || {
        test_hub::listed_chat(&client, &chat.id).activity.status == protocol::client::chat_controls::ChatStatus::Idle
    });
}
