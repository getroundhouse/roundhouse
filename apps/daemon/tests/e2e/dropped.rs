#![cfg(test)]

use protocol::event::{EventBody, ExitReason};
use protocol::model::SessionStatus;

use crate::support::{
    TIMEOUT, TestDaemon, assert_gapless, assistant_text, is_alive, read_all, started_pid, wait_for_status,
    wait_for_turn_end, wait_until,
};

#[cfg(unix)]
fn hub_logged(daemon: &TestDaemon, event: &str) -> usize {
    let log = std::fs::read_to_string(daemon.hub_log()).unwrap_or_default();
    log.lines().filter(|line| line.contains(&format!("\"event\":\"{event}\""))).count()
}

#[cfg(unix)]
fn worker_logged(daemon: &TestDaemon, event: &str) -> usize {
    let needle = format!("\"event\":\"{event}\"");
    std::fs::read_dir(daemon.paths().worker_logs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "log"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .map(|log| log.lines().filter(|line| line.contains(&needle)).count())
        .sum()
}

/// The local provider says a killed worker is gone once the system lets go of its claim.
#[test]
fn a_worker_killed_while_the_hub_runs_is_found_gone_and_the_next_prompt_gets_a_new_one() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first; hang", None).unwrap();
    // Said, so the agent has taken the prompt, which a worker killed before it had would leave sent and not answered.
    wait_until("the agent to take the prompt", || assistant_text(&read_all(&client, &session.id)) == "first");
    let pid = started_pid(&read_all(&client, &session.id)).unwrap();
    let before = daemon.recorded_processes(&workspace);
    let Some(agent) = before.iter().find(|record| record.pid == pid) else {
        panic!("the worker never recorded agent {pid}, recorded {before:?}");
    };
    assert!(agent.is_running(), "recorded {agent:?}, running since {:?}", process::start_time(pid));

    TestDaemon::kill_worker(daemon.worker_pid());

    // Once the hub has lost it, a request for a worker makes a new one, rather than being refused for want of its
    // provider having been asked.
    wait_until("the hub to have lost the worker", || client.hub_status().unwrap().workers == 0);
    client.workspace_files(&workspace.id).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    let lost = |e: &protocol::event::SessionEvent| {
        matches!(e.body, EventBody::AgentExited { reason: ExitReason::WorkerLost, .. })
    };
    assert!(events.iter().any(lost), "{events:#?}");
    // The next worker can already have the agent's PID. A zombie still has its start time on Unix.
    waiting::thread::until_or_say(
        TIMEOUT,
        "the agent to stop with its worker",
        &mut (),
        |()| !is_alive(pid) || process::start_time(pid).is_some_and(|started| started != agent.started),
        |()| {
            format!(
                "before {before:?}, now {:?}, PID {pid} started {:?}",
                daemon.recorded_processes(&workspace),
                process::start_time(pid)
            )
        },
    );
    client.session_prompt(&session.id, "say:back", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_gapless(&events);
    assert!(assistant_text(&events).ends_with("back"));
}

/// Here the agent is idle, its turn over, so nothing but telling every chat of the workspace records its loss.
#[test]
fn a_chat_with_an_idle_agent_records_its_loss_when_the_worker_is_found_gone() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    TestDaemon::kill_worker(daemon.worker_pid());

    wait_until("the chat to record the loss of its agent", || lost_agents(&read_all(&client, &session.id)) == 1);
}

/// The agent is killed with its worker before it has answered the prompt, so the prompt is dropped before its exit.
#[test]
fn a_chat_whose_agent_is_lost_as_it_starts_still_records_the_loss() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first; hang", None).unwrap();
    wait_until("the agent to start", || started_pid(&read_all(&client, &session.id)).is_some());

    TestDaemon::kill_worker(daemon.worker_pid());

    wait_until("the chat to record the loss of its agent", || lost_agents(&read_all(&client, &session.id)) == 1);
}

fn lost_agents(events: &[protocol::event::SessionEvent]) -> usize {
    let lost = |e: &&protocol::event::SessionEvent| {
        matches!(e.body, EventBody::AgentExited { reason: ExitReason::WorkerLost, .. })
    };
    events.iter().filter(lost).count()
}

/// The hub is stalled, so it says nothing for longer than the 3 s a worker in a test waits, and the worker dials again.
/// Where the hub can be stopped by a signal.
#[cfg(unix)]
#[test]
fn a_connection_the_worker_drops_is_replaced_by_the_one_it_dials_and_the_agents_turn_finishes() {
    use crate::carrying_on::assert_one_agent_said_it_all_once;
    use crate::support::{Gate, signal};

    struct ContinueOnDrop(u32);
    impl Drop for ContinueOnDrop {
        fn drop(&mut self) {
            signal(self.0, libc::SIGCONT);
        }
    }

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();

    // Neither the hub nor the worker stops: the hub is held still, and let go once the worker logs that it dropped it.
    let stopped = ContinueOnDrop(daemon.hub_pid());
    signal(daemon.hub_pid(), libc::SIGSTOP);
    wait_until("the worker to drop the silent connection to the hub", || worker_logged(&daemon, "hub.dropped") > 0);
    drop(stopped);

    wait_until("the hub to have lost the connection", || hub_logged(&daemon, "worker.disconnected") > 0);
    wait_until("the worker to be carried on with", || hub_logged(&daemon, "recovery.worker_connected") > 0);
    assert!(is_alive(agent), "the connection dropping ended the agent");
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_one_agent_said_it_all_once(&events, "beforeafter");
}
