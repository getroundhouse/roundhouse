#![cfg(test)]

use std::process::{Command, Stdio};
use std::time::Duration;

use client_core::ClientError;
use protocol::client::ErrorCode;
use protocol::event::{EventBody, ExitReason};
use protocol::model::SessionStatus;
use protocol::testing::ENV_TEST_PROCESS;

use crate::support::{
    Gate, TestDaemon, assert_gapless, assistant_text, fake_agent, is_alive, parent_of, pending_approval, read_all,
    signal, started_pid, wait_for_approval, wait_for_status, wait_for_turn_end, wait_until,
};

/// The agent goes with its hub, as when the machine goes down. A hub that only crashed leaves the agent running, as
/// `carrying_on` tests.
#[test]
fn an_agent_gone_with_its_hub_is_interrupted_and_the_next_hub_resumes_the_conversation() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace_planning(&client);
    client.session_prompt(&session.id, "say:remember mango; tool:echo x", None).unwrap();
    wait_for_approval(&client, &session.id);
    let events = read_all(&client, &session.id);
    let agent_pid = events
        .iter()
        .find_map(|e| match &e.body {
            EventBody::AgentStarted { pid, .. } => Some(*pid),
            _ => None,
        })
        .unwrap();
    drop(client);

    daemon.kill_hub_and_workers();
    wait_until("the agent to stop", || !is_alive(agent_pid));

    daemon.start_hub();
    let client = daemon.client();
    let recovered = test_hub::listed_session(&client, &session.id);
    assert_eq!(recovered.status, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    assert_gapless(&events);
    assert_eq!(pending_approval(&events), None, "nobody can answer an approval for a dead agent");
    assert!(events.iter().any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::WorkerLost, .. })));

    let before = events.len();
    client.session_prompt(&session.id, "recall", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_gapless(&events);
    let later = &events[before..];
    // Started again on the same build, so the chat says nothing of a build it moved from.
    let again = |body: &EventBody| matches!(body, EventBody::AgentStarted { resumed: true, previous_build: None, .. });
    assert!(later.iter().any(|e| again(&e.body)), "{later:#?}");
    assert!(assistant_text(later).contains("remember mango"), "{}", assistant_text(later));
}

#[test]
fn an_agent_dying_during_an_approval_closes_it() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace_planning(&client);
    client.session_prompt(&session.id, "tool:echo x", None).unwrap();
    let approval_id = wait_for_approval(&client, &session.id);
    let agent_pid = read_all(&client, &session.id)
        .iter()
        .find_map(|e| match &e.body {
            EventBody::AgentStarted { pid, .. } => Some(*pid),
            _ => None,
        })
        .unwrap();
    signal(agent_pid, libc::SIGKILL);

    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    assert_gapless(&events);
    assert_eq!(pending_approval(&events), None);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::Unexpected, signal: Some(9), .. }))
    );
    let err = client.session_decide(&session.id, &approval_id, protocol::fixtures::allow_once()).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::Conflict));
}

#[test]
fn an_agent_crash_is_reported_and_the_next_prompt_resumes() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:before; crash:3", None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::Unexpected, code: Some(3), .. }))
    );

    client.session_prompt(&session.id, "recall", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert!(assistant_text(&events).contains("say:before"), "{}", assistant_text(&events));
}

#[test]
fn a_missing_agent_binary_is_reported_in_the_log_rather_than_hanging() {
    let bins = tempfile::tempdir().unwrap();
    let claude = bins.path().join("claude");
    std::os::unix::fs::symlink(fake_agent(), &claude).unwrap();
    let claude = claude.into_os_string().into_string().unwrap();
    let daemon = TestDaemon::start_with(vec![(agents::ENV_CLAUDE_BIN, claude.clone())]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    // Making the chat asked the binary for its models.
    std::fs::remove_file(&claude).unwrap();
    let prompt = client.session_prompt(&session.id, "say:hi", None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    let reported = events.iter().any(|e| match &e.body {
        EventBody::AgentExited { reason: ExitReason::StartFailed, stderr_tail, .. } => {
            stderr_tail.iter().any(|line| line.contains(&claude))
        }
        _ => false,
    });
    assert!(reported, "{events:#?}");
    let dropped = events.iter().any(|e| matches!(e.body, EventBody::PromptDropped { prompt: p } if p == prompt));
    assert!(dropped, "it never reached an agent: {events:#?}");
}

#[test]
fn killing_the_hub_and_worker_together_cannot_lead_to_two_agents() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first; hang", None).unwrap();
    let mut agent_pid = 0;
    wait_until("the tool to start", || {
        let events = read_all(&client, &session.id);
        agent_pid = started_pid(&events).unwrap_or(0);
        agent_pid != 0 && assistant_text(&events).contains("first")
    });
    let worker_pid = parent_of(agent_pid);
    drop(client);
    signal(worker_pid, libc::SIGKILL);
    daemon.kill_hub();
    assert!(is_alive(agent_pid), "the fake keeps hanging after its stdin closes, like a real long tool");

    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "say:second", None).unwrap();
    wait_until("the second turn to finish", || assistant_text(&read_all(&client, &session.id)).ends_with("second"));
    assert!(!is_alive(agent_pid), "the old agent must be gone before a new one runs on its conversation");
}

fn patient_with_output() -> worker::Timers {
    worker::Timers { agent_drain: Duration::from_mins(1), ..worker::Timers::FOR_TESTS }
}

#[test]
fn the_next_hub_waits_for_a_worker_the_last_one_left_still_stopping_and_recovers_once_it_has_gone() {
    // The test daemon stops its worker once this process exits and the worker has no hub. Closing the pipe lets
    // the test choose when, and also lets it exit if the test fails.
    let mut test_process = Command::new("cat").env_clear().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut daemon =
        TestDaemon::start_with(vec![patient_with_output().env(), (ENV_TEST_PROCESS, test_process.id().to_string())]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let go = Gate::new(&daemon, "late-output");
    client.session_prompt(&session.id, &format!("late:{go}:ghost; say:first; hang"), None).unwrap();
    wait_until("the agent to leave its output open", || assistant_text(&read_all(&client, &session.id)) == "first");
    let agent_pid = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker_pid = daemon.worker_pid();
    drop(client);

    // The old hub must be gone before the worker starts stopping, so it can't end the worker through its provider.
    daemon.kill_hub();
    drop(test_process.stdin.take());
    assert!(test_process.wait().unwrap().success());
    wait_until("the agent to stop", || !is_alive(agent_pid));
    assert!(is_alive(worker_pid), "the worker should still be waiting for its agent's last output");

    // The next hub serves while the worker drains. Shorten the startup wait since this worker won't dial again.
    daemon.env.set(ENV_TEST_PROCESS, std::process::id().to_string());
    let quick = hub::Timers { before_serving: Duration::from_millis(500), ..hub::Timers::FOR_TESTS };
    let (name, value) = quick.env();
    daemon.env.set(name, value);
    daemon.start_hub();
    let client = daemon.client();
    assert!(is_alive(worker_pid), "the next hub ended a worker that wasn't gone");
    assert_eq!(
        test_hub::listed_session(&client, &session.id).status,
        SessionStatus::Running,
        "the next hub interrupted the session before its worker was gone"
    );

    go.open();
    wait_until("the worker to stop", || !is_alive(worker_pid));
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    client.session_prompt(&session.id, "say:second", None).unwrap();
    wait_until("the second turn to finish", || assistant_text(&read_all(&client, &session.id)).ends_with("second"));
}

/// Something the agent started keeps its stdout open, so the worker can't report the exit until that's read.
#[test]
fn a_prompt_sent_as_the_agent_dies_goes_to_a_new_one_after_the_last_the_old_one_said() {
    let daemon = TestDaemon::start_with(vec![patient_with_output().env()]);
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let output = Gate::new(&daemon, "late-output");
    client.session_prompt(&session.id, &format!("late:{output}:ghost; crash:3"), None).unwrap();
    let mut first = None;
    wait_until("the agent to start", || {
        first = started_pid(&read_all(&client, &session.id));
        first.is_some()
    });
    wait_until("the agent to die", || !is_alive(first.unwrap()));

    let prompt = client.session_prompt(&session.id, "say:after", None).unwrap();
    assert!(!read_all(&client, &session.id).iter().any(|e| matches!(e.body, EventBody::AgentExited { .. })));
    output.open();

    wait_until("a new agent to answer", || assistant_text(&read_all(&client, &session.id)).contains("after"));
    let events = read_all(&client, &session.id);
    assert_gapless(&events);
    let places = |found: &dyn Fn(&EventBody) -> bool| -> Vec<usize> {
        events.iter().enumerate().filter(|(_, e)| found(&e.body)).map(|(at, _)| at).collect()
    };
    let last_said = places(&|body| matches!(body, EventBody::AgentOther { kind, .. } if kind == "late_marker"));
    let exited = places(&|body| matches!(body, EventBody::AgentExited { reason: ExitReason::Unexpected, .. }));
    let started = places(&|body| matches!(body, EventBody::AgentStarted { .. }));
    let taken = places(&|body| matches!(body, EventBody::PromptTaken { prompt: of } if *of == prompt));
    let ([said], [exit], [_, again], [taken]) = (&last_said[..], &exited[..], &started[..], &taken[..]) else {
        panic!("said {last_said:?}, exited {exited:?}, started {started:?}, taken {taken:?}: {events:#?}")
    };
    assert!(said < exit && exit < again && again < taken, "{events:#?}");
    let read = std::fs::read_to_string(daemon.agent_state().join("read-prompts")).unwrap();
    assert_eq!(read.lines().filter(|line| *line == "say:after").count(), 1, "{read}");
}
