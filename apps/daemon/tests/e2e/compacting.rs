#![cfg(test)]

use client_core::Written;
use protocol::client::agent::PromptSent;
use protocol::event::{CompactedBy, CompactionOutcome, EventBody};
use protocol::model::SessionStatus;
use protocol::prompt::Prompt;

use crate::support::calls::wait_for_tool;
use crate::support::{Gate, TestDaemon, read_all, wait_for_turn_end, wait_until};

#[test]
fn a_compaction_asked_for_is_recorded_and_answered_and_its_turn_says_it_was_only_that() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    client.session_compact(&session.id, Some("Keep the greeting")).unwrap();

    let events = wait_for_turn_end(&client, &session.id, 2);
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
    wait_until("the agent to be idle", || client.session_get(&session.id).unwrap().status == SessionStatus::Idle);
}

/// One typed while the agent works can't go into its turn, so it waits in the queue, and the agent compacts once the
/// turn ends. Sent as every client sends what's typed, `roundhouse prompt` too.
#[test]
fn a_compact_typed_mid_turn_waits_in_the_queue_and_the_agent_compacts_once_its_turn_ends() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("hang-until:{tool}"), None).unwrap();
    wait_for_tool(&client, &session.id);

    let typed = Written { client_msg_id: "m".into(), prompt: Prompt::new("/compact Keep the greeting") };
    let sent = client.send_prompt(&session.id, &typed).unwrap();
    let meanwhile = read_all(&client, &session.id);
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 3);

    let PromptSent::Queued { session: queued } = sent else { panic!("{sent:?}") };
    let keeping = queued.queued.iter().map(|q| q.compaction.as_ref().map(|c| c.keeping.as_deref())).collect::<Vec<_>>();
    assert_eq!(keeping, [Some(Some("Keep the greeting"))]);
    assert!(!meanwhile.iter().any(|e| matches!(e.body, EventBody::CompactionAsked { .. })), "not mid-turn");
    let asked = events
        .iter()
        .find(|e| matches!(&e.body, EventBody::CompactionAsked { client_msg_id: Some(id), .. } if id.as_str() == "m"))
        .map(|e| e.seq)
        .expect("the request, recorded under its ID once the turn ended");
    assert!(
        events.iter().any(|e| matches!(e.body, EventBody::AgentCompacted { asked: Some(named), .. } if named == asked))
    );
    assert!(client.session_get(&session.id).unwrap().queued.is_empty());
}
