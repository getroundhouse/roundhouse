//! The worker is stopped with SIGSTOP, so the hub keeps answering while its idle timer ends the connection. Where a
//! process can be stopped by a signal.

#![cfg(test)]
#![cfg(unix)]

use protocol::event::{EventBody, SessionEvent, TurnOutcome};

use crate::support::{
    Gate, TestDaemon, assert_gapless, assistant_text, is_alive, read_all, signal, started_pid, wait_for_approval,
    wait_for_turn_end, wait_until,
};

fn hub_logged(daemon: &TestDaemon, event: &str) -> usize {
    let log = std::fs::read_to_string(daemon.hub_log()).unwrap_or_default();
    log.lines().filter(|line| line.contains(&format!("\"event\":\"{event}\""))).count()
}

/// Returns once the hub has lost its connection, which takes the hub's idle timer, since a stopped worker sends no
/// keep-alives.
pub(crate) fn cut_off(daemon: &TestDaemon) -> u32 {
    let worker = daemon.worker_pid();
    signal(worker, libc::SIGSTOP);
    waiting::thread::wait("the hub to lose the worker", || hub_logged(daemon, "worker.disconnected") > 0);
    worker
}

pub(crate) fn mended(daemon: &TestDaemon, worker: u32) {
    let before = hub_logged(daemon, "recovery.worker_connected");
    signal(worker, libc::SIGCONT);
    waiting::thread::wait("the worker to be carried on with", || {
        hub_logged(daemon, "recovery.worker_connected") > before
    });
}

/// While the worker is stopped with `SIGSTOP`, any request that waited for it would block until `mended` sends
/// `SIGCONT`, so bounding the call by `waiting::LIMIT` proves the hub answers without the worker.
fn quickly<T: Send>(what: &str, request: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let (done, answer) = flume::bounded(1);
        scope.spawn(move || {
            let _ = done.send(request());
        });
        answer.recv_timeout(waiting::LIMIT).unwrap_or_else(|_| panic!("{what} waited for the cut-off worker"))
    })
}

fn recorded(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> bool {
    events.iter().any(|event| wanted(&event.body))
}

#[test]
fn prompts_sent_while_the_worker_is_cut_off_are_recorded_at_once_and_reach_the_agent_in_order() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker = cut_off(&daemon);

    let (alpha, _) = quickly("a prompt", || client.session_prompt(&session.id, "say:alpha", None).unwrap());
    let (beta, _) = quickly("a second prompt", || client.session_prompt(&session.id, "say:beta", None).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&daemon, worker);
    tool.open();
    wait_until("both prompts to be taken", || assistant_text(&read_all(&client, &session.id)).ends_with("beta"));

    let said = assistant_text(&read_all(&client, &session.id));
    assert!(recorded(&meanwhile, |b| matches!(b, EventBody::UserPrompt { .. })), "recorded as they were sent");
    assert!(alpha < beta && said.find("alpha") < said.find("beta"), "in order: {said}");
    assert!(is_alive(agent), "the same agent took them");
    assert_gapless(&read_all(&client, &session.id));
}

#[test]
fn a_stop_while_the_worker_is_cut_off_is_answered_at_once_takes_back_what_waits_and_stops_the_turn_once_it_is_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let worker = cut_off(&daemon);
    let (waiting, _) = quickly("a prompt", || client.session_prompt(&session.id, "say:never", None).unwrap());

    quickly("a stop", || client.session_cancel(&session.id).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&daemon, worker);
    let events = wait_for_turn_end(&client, &session.id, 1);

    let dropped = |b: &EventBody| matches!(b, EventBody::PromptDropped { prompt } if *prompt == waiting);
    assert!(recorded(&meanwhile, dropped), "what waited was taken back at once");
    let cancelled = |b: &EventBody| matches!(b, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. });
    assert!(recorded(&events, cancelled), "the turn was stopped once the worker was back");
    assert!(!assistant_text(&events).contains("never"));
}

#[test]
fn an_approval_answered_while_the_worker_is_cut_off_reaches_the_agent_once_it_is_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace_planning(&client);
    client.session_prompt(&session.id, "tool:echo x > x.txt", None).unwrap();
    let approval = wait_for_approval(&client, &session.id);
    let worker = cut_off(&daemon);

    quickly("an answer", || client.session_decide(&session.id, &approval, protocol::fixtures::allow_once()).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&daemon, worker);
    let events = wait_for_turn_end(&client, &session.id, 1);

    assert!(recorded(&meanwhile, |b| matches!(b, EventBody::ApprovalResolved { .. })), "recorded as it's answered");
    assert!(std::path::PathBuf::from(workspace.path.unwrap()).join("x.txt").exists(), "the agent ran what was allowed");
    assert_gapless(&events);
}
