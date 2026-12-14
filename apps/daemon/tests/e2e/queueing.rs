//! The hub's own tests, in its `hub/queues`, have what the queue takes and refuses, and when the hub sends what's in
//! it.

#![cfg(test)]

use client_core::Connection;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{ClientMessageId, QueuedPrompt, Seq, SessionId, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};

use crate::support::calls::wait_for_tool;
use crate::support::{TestDaemon, assistant_text, wait_for_status, wait_for_turn_end, wait_until};

fn sent_at(events: &[SessionEvent], id: &str) -> Option<Seq> {
    events.iter().find_map(|e| match &e.body {
        EventBody::UserPrompt { client_msg_id: Some(sent), .. } if sent.as_str() == id => Some(e.seq),
        _ => None,
    })
}

fn queue(client: &Connection, session_id: &SessionId, id: &str, text: &str) -> Vec<QueuedPrompt> {
    client.session_queue(session_id, ClientMessageId::from(id), text).unwrap().queued
}

/// A hub that was going to send the queue itself would have sent the first before this reached the session, since it
/// decides as it takes the session on.
fn send_the_second_and_see_the_first_was_held(client: &Connection, session_id: &SessionId, turns: usize) {
    client.session_send_queued(session_id, "q2".into()).unwrap();
    let events = wait_for_turn_end(client, session_id, turns);
    assert!(sent_at(&events, "q2").unwrap() < sent_at(&events, "q1").unwrap(), "held until the person sent from it");
    assert_eq!(assistant_text(&events), "sent from the queuefirst in line");
    let sent = client.session_get(session_id).unwrap();
    assert!(!sent.queue_held && sent.queued.is_empty());
}

#[test]
fn a_stopped_queue_stays_held_through_a_restart_until_the_person_sends_from_it() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    wait_for_tool(&client, &session.id);
    queue(&client, &session.id, "q1", "say:first in line");
    queue(&client, &session.id, "q2", "say:sent from the queue");
    client.session_cancel(&session.id).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Idle);
    assert!(client.session_get(&session.id).unwrap().queue_held);

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let found = client.session_get(&session.id).unwrap();
    assert!(found.queue_held && found.queued.len() == 2);

    // The stopped turn, then the one the person sent, and the one sent after it.
    send_the_second_and_see_the_first_was_held(&client, &session.id, 3);
}

#[test]
fn a_queue_whose_agent_went_away_mid_turn_is_held_and_sending_from_it_resumes_the_conversation() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    wait_for_tool(&client, &session.id);
    queue(&client, &session.id, "q1", "say:first in line");
    queue(&client, &session.id, "q2", "say:sent from the queue");

    daemon.kill_hub_and_workers();
    daemon.start_hub();
    let client = daemon.client();
    let found = client.session_get(&session.id).unwrap();
    assert_eq!(found.status, SessionStatus::Interrupted);
    assert!(found.queue_held);

    // The turn that went away never ended.
    send_the_second_and_see_the_first_was_held(&client, &session.id, 2);
}

#[test]
fn a_new_hub_sends_a_queue_the_last_one_left_ready() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    daemon.kill_hub();
    // As a hub that went away with the agent idle, and before the queue went, leaves it.
    let store =
        hub::store::Store::open(&daemon.paths().database, &daemon.paths().backups_dir, hub::HubBrowser::CantRun)
            .unwrap();
    for (id, text) in [("q1", "say:first"), ("q2", "say:second")] {
        let prompt = QueuedPrompt {
            intent: None,
            client_msg_id: id.into(),
            prompt: Prompt::new(text),
            from: PromptFrom::Person,
            compaction: None,
        };
        assert!(matches!(store.queue_prompt(&session.id, &prompt).unwrap(), hub::store::Queued::Done(_)));
    }
    drop(store);

    daemon.start_hub();

    let client = daemon.client();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert!(sent_at(&events, "q1").unwrap() < sent_at(&events, "q2").unwrap(), "in order");
    assert_eq!(assistant_text(&events), "firstsecond");
    wait_until("the queue to empty", || client.session_get(&session.id).unwrap().queued.is_empty());
}

#[test]
fn an_agent_steers_a_working_chat_and_changes_the_queue_across_workspaces() {
    use protocol::capability::settings::Settings;
    use protocol::link::Link;
    use protocol::model::AgentKind;
    use serde_json::{Value, json};

    use crate::support::{Gate, calls};

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (home, caller) = daemon.workspace(&client);
    let other = client.workspace_create(&home.project_id, None, None, None).unwrap();
    let target = client.session_create(&other.id, AgentKind::Claude, Settings::default(), None).unwrap().id;
    let chat = Link::Session(target.clone()).to_string();
    let gate = Gate::new(&daemon, "work");
    client.session_prompt(&target, &format!("hang-until:{gate}"), None).unwrap();
    wait_for_tool(&client, &target);
    queue(&client, &target, "q1", "say:original");
    let call = |tool: &str, args: Value, turn| {
        let replies = calls::run(&client, &caller.id, &format!("mcp:{tool} {args}"), turn);
        let [(text, false)] = replies.as_slice() else { panic!("expected a successful call, got {replies:?}") };
        serde_json::from_str::<Value>(text).unwrap()
    };
    let sent = call("prompt_chat", json!({"chat":chat,"text":"say:steered"}), 1);
    assert_eq!(sent["delivery"], "sent");
    gate.wait_for_a_prompt();
    let later = call("prompt_chat", json!({"chat":chat,"text":"say:never","deliver":"queue"}), 2);
    assert_eq!(later["delivery"], "queued");
    call("change_chat_queue", json!({"chat":chat,"queued_prompt_id":"q1","action":"edit","text":"say:revised"}), 3);
    let waiting = client.session_get(&target).unwrap().queued;
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].prompt.text, "say:revised");
    assert_eq!(waiting[0].from, PromptFrom::Session { session: caller.id.clone() });
    assert_eq!(waiting[1].from, PromptFrom::Session { session: caller.id.clone() });
    call(
        "change_chat_queue",
        json!({"chat":later["chat"],"queued_prompt_id":later["queued_prompt_id"],"action":"remove"}),
        4,
    );
    call("change_chat_queue", json!({"chat":chat,"queued_prompt_id":"q1","action":"send_now"}), 5);
    assert!(client.session_get(&target).unwrap().queued.is_empty());
    gate.open();
    let events = wait_for_turn_end(&client, &target, 1);
    assert!(events.iter().any(|event| matches!(&event.body,
        EventBody::UserPrompt {prompt,from:PromptFrom::Session{ session },..}
            if *session==caller.id && prompt.text=="say:steered"
    )));
    let revised = sent_at(&events, "q1").unwrap();
    assert!(events.iter().any(|event| event.seq == revised
        && matches!(&event.body,
            EventBody::UserPrompt {from:PromptFrom::Session{ session },..} if *session==caller.id
        )));
    assert!(!assistant_text(&events).contains("never"));
}
