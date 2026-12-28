#![cfg(test)]

use client_core::Connection;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId};

use crate::support::calls::wait_for_tool;
use crate::support::{Gate, TestDaemon, assistant_text, read_all, signal, wait_for_turn_end, wait_until};

fn position(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> Option<Seq> {
    events.iter().find(|e| wanted(&e.body)).map(|e| e.seq)
}

/// Returns once the agent has read the prompt, which it hasn't taken yet. Recording it isn't enough, since the hub
/// delivers it after, and an agent that went away first would have it delivered to the one that replaces it.
fn waiting_prompt(daemon: &TestDaemon, client: &Connection, session_id: &SessionId) -> Seq {
    client.session_prompt(session_id, "hang", None).unwrap();
    wait_for_tool(client, session_id);
    let steered = client.session_prompt(session_id, "say:never", None).unwrap();
    wait_for_read(daemon, "say:never");
    steered
}

/// The fake agent notes the prompt as it says it queued it, which the adapter doesn't record.
fn wait_for_read(daemon: &TestDaemon, text: &str) {
    let read = daemon.agent_state().join("read-prompts");
    wait_until("the agent to read the prompt", || {
        std::fs::read_to_string(&read).is_ok_and(|read| read.lines().any(|line| line == text))
    });
}

fn wait_for_unconfirmed(client: &Connection, session_id: &SessionId, prompt: Seq) {
    wait_until("the prompt to be shown as unconfirmed", || {
        read_all(client, session_id)
            .iter()
            .any(|e| matches!(e.body, EventBody::PromptUnconfirmed { prompt: p, withdrawn: false } if p == prompt))
    });
}

#[test]
fn a_prompt_sent_mid_turn_joins_that_turn_once_the_running_tool_has_finished() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    let first = client.session_prompt(&session.id, &format!("hang-until:{tool}"), None).unwrap();
    wait_for_tool(&client, &session.id);

    let steered = client.session_prompt(&session.id, "say:steered", None).unwrap();
    tool.wait_for_a_prompt();
    let meanwhile = read_all(&client, &session.id);
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);

    let taken =
        |prompt: Seq| move |body: &EventBody| matches!(body, EventBody::PromptTaken { prompt: p } if *p == prompt);
    assert!(position(&meanwhile, taken(first)).is_some(), "the first prompt was taken as its turn began");
    assert!(position(&meanwhile, taken(steered)).is_none(), "not while the tool runs");
    let finished = position(&events, |b| matches!(b, EventBody::AgentUser { .. })).unwrap();
    let taken_at = position(&events, taken(steered)).expect("taken in the end");
    assert!(taken_at > finished, "after the tool's result");
    assert!(assistant_text(&events).ends_with("steered"));
    let ended = events.iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
    assert_eq!(ended, 1, "both prompts share the turn's result");
}

#[test]
fn stopping_drops_a_prompt_the_agent_hadnt_taken() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    wait_for_tool(&client, &session.id);
    let steered = client.session_prompt(&session.id, "say:never", None).unwrap();

    client.session_cancel(&session.id).unwrap();

    let events = wait_for_turn_end(&client, &session.id, 1);
    let dropped = position(&events, |b| matches!(b, EventBody::PromptDropped { prompt } if *prompt == steered));
    assert!(dropped.is_some(), "{events:#?}");
    assert!(position(&events, |b| matches!(b, EventBody::PromptTaken { prompt } if *prompt == steered)).is_none());
    assert!(!assistant_text(&events).contains("never"));
}

fn agent_pid(client: &Connection, session_id: &SessionId) -> u32 {
    read_all(client, session_id)
        .iter()
        .find_map(|e| match e.body {
            EventBody::AgentStarted { pid, .. } => Some(pid),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_prompt_the_agent_had_read_but_not_taken_when_it_died_is_unconfirmed() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let steered = waiting_prompt(&daemon, &client, &session.id);

    signal(agent_pid(&client, &session.id), libc::SIGKILL);

    wait_for_unconfirmed(&client, &session.id, steered);
}
