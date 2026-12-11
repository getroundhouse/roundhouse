#![cfg(test)]

use client_core::Connection;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId};

use crate::support::calls::wait_for_tool;
use crate::support::{Gate, TestDaemon, assistant_text, parent_of, read_all, signal, wait_for_turn_end, wait_until};

fn position(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> Option<Seq> {
    events.iter().find(|e| wanted(&e.body)).map(|e| e.seq)
}

/// Returns once the agent has read the prompt, which it hasn't taken yet. Recording it isn't enough, since the hub
/// delivers it after, and an agent that went away first would have it delivered to the one that replaces it.
fn waiting_prompt(daemon: &TestDaemon, client: &Connection, session_id: &SessionId) -> Seq {
    client.session_prompt(session_id, "hang", None).unwrap();
    wait_for_tool(client, session_id);
    let (steered, _) = client.session_prompt(session_id, "say:never", None).unwrap();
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

fn wait_for_drop(client: &Connection, session_id: &SessionId, prompt: Seq) {
    wait_until("the prompt to be dropped", || {
        read_all(client, session_id)
            .iter()
            .any(|e| matches!(e.body, EventBody::PromptDropped { prompt: p } if p == prompt))
    });
}

#[test]
fn a_prompt_sent_mid_turn_is_taken_only_once_the_running_tool_has_finished() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    let (first, _) = client.session_prompt(&session.id, &format!("hang-until:{tool}"), None).unwrap();
    wait_for_tool(&client, &session.id);

    let (steered, _) = client.session_prompt(&session.id, "say:steered", None).unwrap();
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
}

#[test]
fn stopping_drops_a_prompt_the_agent_hadnt_taken() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    wait_for_tool(&client, &session.id);
    let (steered, _) = client.session_prompt(&session.id, "say:never", None).unwrap();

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
fn a_prompt_the_agent_hadnt_taken_when_it_died_is_dropped() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let steered = waiting_prompt(&daemon, &client, &session.id);

    signal(agent_pid(&client, &session.id), libc::SIGKILL);

    wait_for_drop(&client, &session.id, steered);
}

#[test]
fn a_prompt_the_agent_hadnt_taken_when_its_worker_was_lost_is_dropped() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let steered = waiting_prompt(&daemon, &client, &session.id);

    signal(parent_of(agent_pid(&client, &session.id)), libc::SIGKILL);

    wait_for_drop(&client, &session.id, steered);
}

#[test]
fn a_prompt_the_agent_hadnt_taken_when_it_went_with_its_hub_is_dropped() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let steered = waiting_prompt(&daemon, &client, &session.id);

    daemon.kill_hub_and_workers();
    daemon.start_hub();

    wait_for_drop(&daemon.client(), &session.id, steered);
}

/// The agent has no way to say so once its worker is lost, as it would have with the hub there.
#[test]
fn a_prompt_the_agent_hadnt_taken_when_its_hub_went_away_is_dropped_if_its_worker_is_lost_first() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let steered = waiting_prompt(&daemon, &client, &session.id);
    let worker = parent_of(agent_pid(&client, &session.id));
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    signal(worker, libc::SIGKILL);

    wait_for_drop(&client, &session.id, steered);
}

#[test]
fn a_prompt_the_agent_hadnt_taken_when_its_hub_went_away_is_taken_once_the_next_hub_carries_on() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    let (first, _) = client.session_prompt(&session.id, &format!("hang-until:{tool}"), None).unwrap();
    wait_for_tool(&client, &session.id);
    let (steered, _) = client.session_prompt(&session.id, "say:steered", None).unwrap();
    wait_for_read(&daemon, "say:steered");
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);
    let taken = |prompt: Seq| {
        events.iter().filter(|e| matches!(e.body, EventBody::PromptTaken { prompt: p } if p == prompt)).count()
    };
    assert_eq!((taken(first), taken(steered)), (1, 1), "{events:#?}");
    assert!(!events.iter().any(|e| matches!(e.body, EventBody::PromptDropped { .. })), "{events:#?}");
    assert_eq!(assistant_text(&events), "steered");
}
