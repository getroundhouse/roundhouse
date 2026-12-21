#![cfg(test)]

use std::process::{Command, Stdio};
use std::time::Duration;

use hub::Timers;
use protocol::event::EventBody;
use protocol::model::SessionStatus;

use crate::support::{
    TIMEOUT, TestDaemon, assistant_text, is_alive, latest_started_pid, parent_of, patient_with_workers, read_all,
    signal, wait_for_turn_end, wait_until,
};

#[test]
fn a_clean_hub_stop_stops_workers_and_agents_and_the_next_hub_resumes() {
    let mut daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    let agent_pid = events
        .iter()
        .find_map(|e| match &e.body {
            EventBody::AgentStarted { pid, .. } => Some(*pid),
            _ => None,
        })
        .unwrap();

    client.stop_hub().unwrap();
    assert!(!local_hub::is_running(&daemon.paths()));
    let mut hub = daemon.hub.take().unwrap();
    // Long before the hub would give up on a stuck worker, so this was a clean stop.
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    assert!(!is_alive(agent_pid));
    let found = local_hub::connect_local(daemon.runtime(), &daemon.paths(), "test");
    assert!(found.is_err_and(|e| client_core::hub_is_missing(&e)), "a client should find no hub");

    daemon.start_hub();
    let client = daemon.client();
    // It was idle when stopped, so there's nothing to report as interrupted.
    assert_eq!(test_hub::listed_session(&client, &session.id).status, SessionStatus::Idle);
    client.session_prompt(&session.id, "recall", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert!(assistant_text(&events).contains("say:first"));
}

#[test]
fn stopping_a_hub_with_several_workers_is_quick() {
    let mut daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let client = daemon.client();
    for _ in 0..4 {
        let (workspace, _) = daemon.workspace(&client);
        client.workspace_files(&workspace.id).unwrap();
    }
    assert_eq!(client.hub_status().unwrap().workers, 4);

    client.hub_shutdown().unwrap();

    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
}

#[test]
fn a_hub_stop_ends_the_agents_of_a_worker_that_doesnt_stop() {
    let grace = Duration::from_secs(1);
    let mut daemon = TestDaemon::start_with(vec![Timers { shutdown_grace: grace, ..Timers::FOR_TESTS }.env()]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    // Until the turn is stopped. An agent whose input closes finishes its turn first, so it never exits by itself.
    client.session_prompt(&session.id, "hang", None).unwrap();
    let mut agent = None;
    wait_until("the agent to start", || {
        agent = latest_started_pid(&read_all(&client, &session.id));
        agent.is_some()
    });
    let agent = agent.unwrap();
    // So it can't stop its agents when it's asked to.
    signal(parent_of(agent), libc::SIGSTOP);

    client.hub_shutdown().unwrap();

    let mut hub = daemon.hub.take().unwrap();
    waiting::thread::until(grace + TIMEOUT, "the hub didn't exit", || !matches!(hub.try_wait(), Ok(None)));
    wait_until("the agent to stop", || !is_alive(agent));
}

#[test]
fn a_tests_hub_stops_once_the_test_has_gone() {
    // Standing in for the test, which can be killed before it stops its hub. It runs until it's killed.
    let mut test = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut daemon = TestDaemon::start_with(vec![(protocol::testing::ENV_TEST_PROCESS, test.id().to_string())]);
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    client.workspace_files(&workspace.id).unwrap();
    assert_eq!(client.hub_status().unwrap().workers, 1);

    test.kill().unwrap();
    test.wait().unwrap();

    let mut hub = daemon.hub.take().unwrap();
    wait_until("the hub to exit", || !matches!(hub.try_wait(), Ok(None)));
    assert!(hub.try_wait().unwrap().unwrap().success(), "it stopped, rather than failing");
    let log = std::fs::read_to_string(daemon.hub_log()).unwrap();
    assert!(log.contains("hub.stops_with_gone"), "{log}");
    assert!(log.contains("hub.stopped"), "{log}");
}

/// A run that's killed before the test starts the next hub, or stops the workers, leaves them with no hub.
#[test]
fn a_tests_worker_left_without_a_hub_stops_once_the_test_has_gone() {
    let mut test = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut daemon = TestDaemon::start_with(vec![(protocol::testing::ENV_TEST_PROCESS, test.id().to_string())]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    let mut agent = None;
    wait_until("the agent to start", || {
        agent = latest_started_pid(&read_all(&client, &session.id));
        agent.is_some()
    });
    let agent = agent.unwrap();
    let worker = parent_of(agent);
    daemon.kill_hub();
    assert!(is_alive(worker), "the worker carries on for a next hub");

    test.kill().unwrap();
    test.wait().unwrap();

    wait_until("the worker to stop", || !is_alive(worker));
    wait_until("the agent to stop", || !is_alive(agent));
}
