//! A provider's worker in a test has no relay to keep, so it notices a dead hub within 3 s, which the next hub's
//! `before_serving` here is far shorter than.

#![cfg(test)]

use std::time::Duration;

use hub::Timers;
use protocol::event::EventBody;

use crate::carrying_on::{assert_one_agent_said_it_all_once, count};
use crate::support::{
    Gate, TestDaemon, assistant_text, is_alive, read_all, started_pid, wait_for_turn_end, wait_until,
};

fn through_a_provider() -> TestDaemon {
    let quick = Timers { before_serving: Duration::from_millis(100), ..Timers::FOR_TESTS };
    let mut daemon = TestDaemon::prepared_with(vec![quick.env()]);
    daemon.make_through_a_provider();
    daemon
}

fn disconnected_workspaces_logged(daemon: &TestDaemon) -> usize {
    let log = std::fs::read_to_string(daemon.hub_log()).unwrap_or_default();
    log.lines().filter(|line| line.contains("recovery.worker_disconnected")).count()
}

#[test]
fn a_worker_that_dials_after_the_next_hub_serves_carries_on_with_its_agent() {
    let mut daemon = through_a_provider();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    drop(client);

    daemon.kill_hub();
    assert!(is_alive(agent), "the crash left the agent running");
    daemon.start_hub();

    let client = daemon.client();
    // Following the chat makes it in the hub before its agent's worker has dialed.
    let _following = client.follow_session(&session.id, protocol::model::Seq::new(1)).unwrap();
    // The hub served without the worker, and left its workspace as it was.
    assert_eq!(client.hub_status().unwrap().workers, 0, "the worker dialed within before_serving");
    assert_eq!(disconnected_workspaces_logged(&daemon), 1);
    assert!(is_alive(agent), "the next hub ended an agent whose worker hadn't dialed yet");
    wait_until("the worker to dial the next hub", || client.hub_status().unwrap().workers == 1);
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_one_agent_said_it_all_once(&events, "beforeafter");
}

/// Starting a worker would end the agent that's at work there.
#[test]
fn a_prompt_sent_before_the_worker_dials_goes_to_its_agent_once_it_has() {
    let mut daemon = through_a_provider();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(client.hub_status().unwrap().workers, 0, "the worker dialed within before_serving");
    client.session_prompt(&session.id, "say:during", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);

    assert!(is_alive(agent), "the agent was replaced");
    assert_eq!(count(&events, |b| matches!(b, EventBody::AgentStarted { .. })), 1, "{events:#?}");
    assert_eq!(count(&events, |b| matches!(b, EventBody::PromptDropped { .. })), 0, "{events:#?}");
    assert_eq!(assistant_text(&events), "firstduring");
}

/// A stop says nothing carries on with a worker, so it ends one the hub has no connection to, through its provider.
#[test]
fn stopping_the_hub_ends_a_worker_that_never_dialed_it() {
    let mut daemon = through_a_provider();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker = daemon.worker_pid();
    drop(client);

    daemon.kill_hub();
    daemon.start_hub();
    assert_eq!(daemon.client().hub_status().unwrap().workers, 0, "the worker dialed within before_serving");
    daemon.stop_hub();

    wait_until("the worker to be ended", || !is_alive(worker));
    wait_until("its agent to be ended", || !is_alive(agent));
}
