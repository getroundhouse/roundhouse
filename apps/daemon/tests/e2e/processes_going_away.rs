//! Processes going away.

#![cfg(test)]

use std::process::{Command, Stdio};
use std::time::Duration;

use client_core::{ClientError, Connection, SubscriptionItem};
use protocol::client::ErrorCode;
use protocol::event::{EventBody, ExitReason, SessionEvent};
use protocol::model::{Seq, SessionStatus};
use protocol::testing::ENV_TEST_PROCESS;

use crate::support::calls::wait_for_tool;
use crate::support::{
    Follower, Gate, Stack, TIMEOUT, assert_gapless, assistant_text, is_alive, latest_started_pid, parent_of,
    pending_approval, read_all, signal, started_pid, wait_for_approval, wait_for_status, wait_for_turn_end, wait_until,
};

/// As when the machine goes down. A hub that only crashed leaves the agent running, as `carrying_on` tests.
#[test]
fn an_agent_gone_with_its_hub_is_interrupted_and_the_next_hub_resumes_the_conversation() {
    let mut stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace_planning(&client);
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

    stack.kill_hub_and_workers();
    wait_until("the agent to stop", || !is_alive(agent_pid));

    stack.start_hub();
    let client = stack.client();
    let recovered = client.session_get(&session.id).unwrap();
    assert_eq!(recovered.status, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    assert_gapless(&events);
    assert_eq!(pending_approval(&events), None, "nobody can answer an approval for a dead agent");
    assert!(events.iter().any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::HubRestart, .. })));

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
fn a_worker_crash_is_reported_and_the_next_prompt_gets_a_new_worker() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    client.session_prompt(&session.id, "hang", None).unwrap();
    // AgentStarted can be recorded while the prompt is still on its way. The tool call proves the turn is underway.
    wait_for_tool(&client, &session.id);
    let agent_pid = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker_pid = stack.worker_pid();

    assert_eq!(signal(worker_pid, libc::SIGKILL), 0);

    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    assert!(events.iter().any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::WorkerLost, .. })));
    wait_until("the agent to stop along with its worker", || !is_alive(agent_pid));

    client.session_prompt(&session.id, "say:back", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_gapless(&events);
    assert!(assistant_text(&events).ends_with("back"));
    assert_ne!(stack.worker_pid(), worker_pid);
}

#[test]
fn an_agent_dying_during_an_approval_closes_it() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace_planning(&client);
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
    let stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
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
    let mut stack = Stack::start();
    stack.kill_hub();
    let mut command = stack.command();
    command.env("ROUNDHOUSE_CLAUDE_BIN", "/nonexistent/claude");
    stack.hub = Some(command.spawn().unwrap().into());
    wait_until("the hub", || Connection::connect(&stack.socket(), "test").is_ok());

    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let (prompt, _) = client.session_prompt(&session.id, "say:hi", None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    let events = read_all(&client, &session.id);
    let reported = events.iter().any(|e| match &e.body {
        EventBody::AgentExited { reason: ExitReason::StartFailed, stderr_tail, .. } => {
            stderr_tail.iter().any(|line| line.contains("/nonexistent/claude"))
        }
        _ => false,
    });
    assert!(reported, "{events:#?}");
    let dropped = events.iter().any(|e| matches!(e.body, EventBody::PromptDropped { prompt: p } if p == prompt));
    assert!(dropped, "it never reached an agent: {events:#?}");
}

#[test]
fn killing_the_hub_and_worker_together_cannot_lead_to_two_agents() {
    let mut stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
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
    stack.kill_hub();
    assert!(is_alive(agent_pid), "the fake keeps hanging after its stdin closes, like a real long tool");

    stack.start_hub();
    let client = stack.client();
    client.session_prompt(&session.id, "say:second", None).unwrap();
    wait_until("the second turn to finish", || assistant_text(&read_all(&client, &session.id)).ends_with("second"));
    assert!(!is_alive(agent_pid), "the old agent must be gone before a new one runs on its conversation");
}

/// A worker's timers that have it wait a minute for an agent's last output, for a test that ends the wait itself.
fn patient_with_output() -> worker::Timers {
    worker::Timers { agent_drain: Duration::from_mins(1), ..worker::Timers::FOR_TESTS }
}

/// A worker that's still stopping neither dials nor is gone, so the next hub waits for it, without ending it, and
/// recovers the workspace once it has gone.
#[test]
fn the_next_hub_waits_for_a_worker_the_last_one_left_still_stopping_and_recovers_once_it_has_gone() {
    // The test daemon stops its worker once this process exits and the worker has no hub. Closing the pipe lets
    // the test choose when, and also lets it exit if the test fails.
    let mut test_process = Command::new("cat").env_clear().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut stack =
        Stack::start_with(vec![patient_with_output().env(), (ENV_TEST_PROCESS, test_process.id().to_string())]);
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let go = Gate::new(&stack, "late-output");
    client.session_prompt(&session.id, &format!("late:{go}:ghost; say:first; hang"), None).unwrap();
    wait_until("the agent to leave its output open", || assistant_text(&read_all(&client, &session.id)) == "first");
    let agent_pid = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker_pid = stack.worker_pid();
    drop(client);

    // The old hub must be gone before the worker starts stopping, so it can't end the worker through its provider.
    stack.kill_hub();
    drop(test_process.stdin.take());
    assert!(test_process.wait().unwrap().success());
    wait_until("the agent to stop", || !is_alive(agent_pid));
    assert!(is_alive(worker_pid), "the worker should still be waiting for its agent's last output");

    // The next hub serves while the worker drains. Shorten the startup wait since this worker won't dial again.
    stack.env.set(ENV_TEST_PROCESS, std::process::id().to_string());
    let quick = hub::Timers { before_serving: Duration::from_millis(500), ..hub::Timers::FOR_TESTS };
    let (name, value) = quick.env();
    stack.env.set(name, value);
    stack.start_hub();
    let client = stack.client();
    assert!(is_alive(worker_pid), "the next hub ended a worker that wasn't gone");
    assert_eq!(
        client.session_get(&session.id).unwrap().status,
        SessionStatus::Running,
        "the next hub interrupted the session before its worker was gone"
    );

    go.open();
    wait_until("the worker to stop", || !is_alive(worker_pid));
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    client.session_prompt(&session.id, "say:second", None).unwrap();
    wait_until("the second turn to finish", || assistant_text(&read_all(&client, &session.id)).ends_with("second"));
}

#[test]
fn an_exit_reported_late_cannot_be_mistaken_for_the_agent_that_replaced_it() {
    // The worker waits a minute for the old agent's last output, rather than a few seconds, so it's this
    // test that ends the wait, however slowly it gets there.
    let stack = Stack::start_with(vec![patient_with_output().env()]);
    let client = stack.client();
    let (_, session) = stack.workspace(&client);

    // Something it started keeps its stdout open, so the worker waits to report the exit, and writes to
    // it when told, just before letting go.
    let go = stack.path("late-output");
    client.session_prompt(&session.id, &format!("say:first; late:{}:ghost; crash:3", go.display()), None).unwrap();
    let mut first = None;
    wait_until("the agent to start", || {
        first = latest_started_pid(&read_all(&client, &session.id));
        first.is_some()
    });
    let first = first.unwrap();
    wait_until("the agent to die", || !is_alive(first));
    let exits =
        |events: &[SessionEvent]| events.iter().filter(|e| matches!(e.body, EventBody::AgentExited { .. })).count();
    assert_eq!(exits(&read_all(&client, &session.id)), 0, "the exit should still be on its way");
    // So the hub resumes the agent's conversation, rather than starting one the CLI refuses as already in use, and the
    // worker launches again without telling the hub, which is #1284. The agent's start can reach the hub after its
    // process has gone.
    let opened = |events: &[SessionEvent]| events.iter().any(|e| matches!(e.body, EventBody::AgentInit { .. }));
    wait_until("the agent's start to be recorded", || opened(&read_all(&client, &session.id)));

    // A prompt in that window goes to a new agent, rather than failing on the dead one's pipe. The new
    // agent leaves text streaming, which the old one's exit mustn't clear.
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let mut follower = Follower::default();
    client.session_prompt(&session.id, "partial:still writing; hang", None).unwrap();
    follower.drain_until(&subscription, "the new agent's text", |f| f.tail_text().contains("still writing"));
    let late = |events: &[SessionEvent]| {
        events.iter().any(|e| matches!(&e.body, EventBody::AgentOther { kind, .. } if kind == "late_marker"))
    };
    assert!(!late(&follower.events), "the new agent should be writing before the old one's last output");
    std::fs::write(&go, "").unwrap();
    let mut second = 0;
    wait_until("a new agent to start", || {
        second = latest_started_pid(&read_all(&client, &session.id)).unwrap_or(first);
        second != first
    });
    follower.drain_until(&subscription, "the old agent's last output", |f| late(&f.events));
    assert_eq!(follower.tail_text(), "still writing", "the old agent's text must not reach anyone");
    follower.drain_until(&subscription, "the old exit to be reported", |f| exits(&f.events) == 1);
    let events = read_all(&client, &session.id);
    assert_gapless(&events);
    assert!(!events.iter().any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::StartFailed, .. })));

    // It's in the log, but it wasn't about the agent running now: not its status, and not its text,
    // either for a client that was watching or for one that starts watching now.
    assert_eq!(client.session_get(&session.id).unwrap().status, SessionStatus::Running);
    assert!(is_alive(second));
    assert_eq!(follower.tail_text(), "still writing");
    let joining = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let snapshot = loop {
        if let SubscriptionItem::Tail(tail) = joining.items.recv_timeout(Duration::from_secs(30)).unwrap() {
            break tail;
        }
    };
    assert_eq!(Follower { events: Vec::new(), tail: snapshot }.tail_text(), "still writing");

    // The hub still knows about the new agent, so losing its worker is noticed and it gets stopped.
    signal(parent_of(second), libc::SIGKILL);
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
    wait_until("the new agent to stop too", || !is_alive(second));
}

#[test]
fn a_prompt_sent_as_the_agent_dies_is_delivered_to_a_new_one() {
    let stack = Stack::start_with(vec![patient_with_output().env()]);
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    for trial in 0..3 {
        // A full stdout pipe can stall the CLI before it crashes. The helper keeps stdout open after the crash,
        // holding the exit report until the replacement answers.
        let output = Gate::new(&stack, &format!("late-output-{trial}"));
        let (crash, _) = client.session_prompt(&session.id, &format!("late:{output}:ghost; crash:3"), None).unwrap();
        let (run, pid) = waiting::thread::until_ok(TIMEOUT, || {
            let events = read_all(&client, &session.id);
            // The hub has to know the crashing CLI opened the conversation before it can resume it.
            let opened = events.iter().find(|e| e.seq > crash && matches!(e.body, EventBody::AgentInit { .. }));
            opened.and_then(|e| e.run).zip(latest_started_pid(&events)).ok_or("the crashing turn didn't start")
        });
        wait_until("the agent to die", || !is_alive(pid));

        let marker = format!("after-{trial}");
        let (prompt, _) = client.session_prompt(&session.id, &format!("say:{marker}"), None).unwrap();

        let old_exit = |e: &SessionEvent| e.run == Some(run) && matches!(e.body, EventBody::AgentExited { .. });
        let events = waiting::thread::until_ok(TIMEOUT, || {
            let events = read_all(&client, &session.id);
            assert!(!events.iter().any(old_exit), "trial {trial} reported the exit before the replacement answered");
            let dropped =
                events.iter().any(|e| matches!(e.body, EventBody::PromptDropped { prompt: p } if p == prompt));
            assert!(!dropped, "trial {trial} dropped the replacement's prompt");
            assistant_text(&events).contains(&marker).then_some(events).ok_or("the replacement didn't answer")
        });
        assert_gapless(&events);
        assert_ne!(latest_started_pid(&events).unwrap(), pid, "trial {trial} didn't start a replacement");
        let failed =
            events.iter().any(|e| matches!(e.body, EventBody::AgentExited { reason: ExitReason::StartFailed, .. }));
        assert!(!failed, "trial {trial} reported a failed start");

        output.open();
        wait_until("the old exit to be reported", || read_all(&client, &session.id).iter().any(old_exit));
        wait_for_status(&client, &session.id, SessionStatus::Idle);
    }

    // The hub must still know about the agent it's on now, so losing it is noticed.
    let (hang, _) = client.session_prompt(&session.id, "hang", None).unwrap();
    wait_until("the agent to take the prompt", || {
        read_all(&client, &session.id)
            .iter()
            .any(|e| matches!(e.body, EventBody::PromptTaken { prompt } if prompt == hang))
    });
    let agent_pid = latest_started_pid(&read_all(&client, &session.id)).unwrap();
    signal(parent_of(agent_pid), libc::SIGKILL);
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);
}
