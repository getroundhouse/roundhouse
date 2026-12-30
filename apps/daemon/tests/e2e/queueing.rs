//! The hub's own tests, in its `hub/queues`, have what the queue takes and refuses, and when the hub sends what's in
//! it.

#![cfg(test)]

use client_core::Connection;
use protocol::client::chat_controls::{ChatStatus, Suspension};
use protocol::client::prompts::PromptsClient;
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{ChatId, ClientMessageId, Seq};
use protocol::prompt::PromptFrom;

use crate::support::calls::wait_for_tool;
use crate::support::{TestDaemon, assistant_text};

fn sent_at(events: &[ChatEvent], id: &str) -> Option<Seq> {
    events.iter().find_map(|e| match &e.body {
        EventBody::UserPrompt { client_msg_id: Some(sent), .. } if sent.as_str() == id => Some(e.seq),
        _ => None,
    })
}

fn queue(client: &Connection, chat_id: &ChatId, id: &str, text: &str) {
    client.chat_queue(chat_id, ClientMessageId::from(id), text).unwrap();
}

#[test]
fn a_queue_whose_agent_went_away_mid_turn_is_held_and_sending_from_it_resumes_the_conversation() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    client.chat_prompt(&chat.id, "hang", None).unwrap();
    wait_for_tool(&daemon, &chat.id);
    queue(&client, &chat.id, "q1", "say:first in line");
    queue(&client, &chat.id, "q2", "say:sent from the queue");

    daemon.kill_hub_and_workers();
    daemon.start_hub();
    let client = daemon.client();
    let found = test_hub::listed_chat(&client, &chat.id);
    assert_eq!(found.activity.status, ChatStatus::Failed);
    assert_eq!(found.delivery.suspended, Some(Suspension::Interrupted));

    // A hub that was going to send the queue itself would have sent the first before this reached the chat, since it
    // decides as it takes the chat on.
    client.chat_send_queued(&chat.id, "q2".into()).unwrap();
    // The turn that went away never ended.
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert!(sent_at(&events, "q2").unwrap() < sent_at(&events, "q1").unwrap(), "held until the person sent from it");
    assert_eq!(assistant_text(&events), "sent from the queuefirst in line");
    let sent = test_hub::listed_chat(&client, &chat.id);
    assert!(sent.delivery.suspended.is_none() && !sent.delivery.has_pending);
    assert!(test_hub::queue(&client, &chat.id).rows.is_empty());
}

#[test]
fn an_agent_steers_a_working_chat_and_changes_the_queue_across_workspaces() {
    use protocol::link::Link;
    use protocol::model::AgentKind;
    use serde_json::{Value, json};

    use crate::support::{Gate, calls};

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (home, caller) = daemon.workspace(&client);
    let other = test_hub::create_workspace(&client, &home.project_id).unwrap();
    let target = test_hub::create_chat(&client, &other.id, AgentKind::Claude);
    let chat = Link::Chat(target.clone()).to_string();
    let gate = Gate::new(&daemon, "work");
    client.chat_prompt(&target, &format!("hang-until:{gate}"), None).unwrap();
    wait_for_tool(&daemon, &target);
    queue(&client, &target, "q1", "say:original");
    let call = |tool: &str, args: Value, turn| {
        let replies = calls::run(&daemon, &client, &caller.id, &format!("mcp:{tool} {args}"), turn);
        let [(text, false)] = replies.as_slice() else { panic!("expected a successful call, got {replies:?}") };
        serde_json::from_str::<Value>(text).unwrap()
    };
    let sent = call("prompt_chat", json!({"chat":chat,"text":"say:steered"}), 1);
    assert_eq!(sent["delivery"], "sent");
    gate.wait_for_a_prompt();
    let later = call("prompt_chat", json!({"chat":chat,"text":"say:never","deliver":"queue"}), 2);
    assert_eq!(later["delivery"], "queued");
    call("change_chat_queue", json!({"chat":chat,"queued_prompt_id":"q1","action":"edit","text":"say:revised"}), 3);
    let waiting = test_hub::queue(&client, &target).rows;
    assert_eq!(waiting.len(), 2);
    let revised = client
        .snapshot(|api: PromptsClient| {
            api.read_queued(target.clone(), waiting[0].client_msg_id.clone(), waiting[0].revision).snapshot()
        })
        .unwrap();
    assert_eq!(revised.prompt.text, "say:revised");
    assert_eq!(waiting[0].from, PromptFrom::Chat { chat: caller.id.clone() });
    assert_eq!(waiting[1].from, PromptFrom::Chat { chat: caller.id.clone() });
    call(
        "change_chat_queue",
        json!({"chat":later["chat"],"queued_prompt_id":later["queued_prompt_id"],"action":"remove"}),
        4,
    );
    call("change_chat_queue", json!({"chat":chat,"queued_prompt_id":"q1","action":"send_now"}), 5);
    assert!(test_hub::queue(&client, &target).rows.is_empty());
    gate.open();
    let events = daemon.wait_for_turn_end(&client, &target, 1);
    assert!(events.iter().any(|event| matches!(&event.body,
        EventBody::UserPrompt {prompt,from:PromptFrom::Chat{ chat },..}
            if *chat==caller.id && prompt.text=="say:steered"
    )));
    let revised = sent_at(&events, "q1").unwrap();
    assert!(events.iter().any(|event| event.seq == revised
        && matches!(&event.body,
            EventBody::UserPrompt {from:PromptFrom::Chat{ chat },..} if *chat==caller.id
        )));
    assert!(!assistant_text(&events).contains("never"));
}
