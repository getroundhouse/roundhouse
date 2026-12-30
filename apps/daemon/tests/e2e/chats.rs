#![cfg(test)]

use client_core::ChatError;
use protocol::client::chats::ChatsClient;
use protocol::client::prompts::PromptRefusal;
use protocol::event::{ChatEvent, EventBody};
use protocol::model::AgentKind;

use crate::support::{Gate, TestDaemon, assistant_text, is_alive, started_pid, wait_until};

#[test]
fn chats_in_a_workspace_run_side_by_side_and_keep_to_themselves() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, first) = daemon.workspace(&client);
    let second = test_hub::create_chat(&client, &workspace.id, AgentKind::Claude);
    // Each says what it's from until both are at work, so each is at work while the other is.
    let (first_says, second_says) = (Gate::new(&daemon, "first"), Gate::new(&daemon, "second"));
    let first_prompt = format!("slow-until:{first_says}:from the first");
    client.chat_prompt(&first.id, &first_prompt, None).unwrap();
    client.chat_prompt(&second, &format!("slow-until:{second_says}:from the second"), None).unwrap();
    let said = |gate: &Gate| std::path::Path::new(&format!("{gate}.said")).exists();
    wait_until("both agents to say something", || said(&first_says) && said(&second_says));
    first_says.open();
    second_says.open();
    let first_events = daemon.wait_for_turn_end(&client, &first.id, 1);
    let second_events = daemon.wait_for_turn_end(&client, &second, 1);
    assert!(assistant_text(&first_events).contains("first") && !assistant_text(&first_events).contains("second"));
    assert!(assistant_text(&second_events).contains("second") && !assistant_text(&second_events).contains("first"));
    assert_ne!(started_pid(&first_events), started_pid(&second_events));
    let when =
        |events: &[ChatEvent], wanted: fn(&EventBody) -> bool| events.iter().find(|e| wanted(&e.body)).unwrap().ts_ms;
    let started: fn(&EventBody) -> bool = |body| matches!(body, EventBody::AgentStarted { .. });
    let ended: fn(&EventBody) -> bool = |body| matches!(body, EventBody::TurnEnded { .. });
    assert!(when(&first_events, started) < when(&second_events, ended), "one waited for the other");
    assert!(when(&second_events, started) < when(&first_events, ended), "one waited for the other");

    crate::support::prompt_and_wait(&client, &first.id, "say:again");
    assert_eq!(test_hub::chat_meta(&client, &first.id).title.as_deref(), Some(first_prompt.as_str()));
}

#[test]
fn closing_a_chat_stops_only_its_agent_and_reopening_continues_it() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, closing) = daemon.workspace(&client);
    let staying = test_hub::create_chat(&client, &workspace.id, AgentKind::Claude);
    client.chat_prompt(&closing.id, "say:remember me", None).unwrap();
    client.chat_prompt(&staying, "say:here", None).unwrap();
    let closing_pid = started_pid(&daemon.wait_for_turn_end(&client, &closing.id, 1)).unwrap();
    let staying_pid = started_pid(&daemon.wait_for_turn_end(&client, &staying, 1)).unwrap();

    client.send(|api: ChatsClient| api.close(closing.id.clone(), false)).wait().unwrap().unwrap();
    let closed = test_hub::chat_meta(&client, &closing.id);
    assert!(closed.closed_at_ms.is_some());
    wait_until("its agent to exit", || !is_alive(closing_pid));
    assert!(is_alive(staying_pid), "the other chat's agent went too");

    let refused = client.chat_prompt(&closing.id, "say:hello?", None).unwrap_err();
    assert!(matches!(refused, ChatError::Refused(PromptRefusal::Other(_))), "{refused}");
    let listed = test_hub::listed_chats(&client, &workspace.id);
    assert_eq!(listed.iter().find(|s| s.id == closing.id).unwrap().closed_at_ms, closed.closed_at_ms);

    client.send(|api: ChatsClient| api.reopen(closing.id.clone())).wait().unwrap().unwrap();
    assert!(test_hub::chat_meta(&client, &closing.id).is_open());
    client.chat_prompt(&closing.id, "recall", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &closing.id, 2);
    assert!(assistant_text(&events).contains("remember me"), "{}", assistant_text(&events));
}
