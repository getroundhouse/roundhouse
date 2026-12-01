//! What a chat does while the hub can't reach its worker, which is alive and running its agent: the worker is stopped
//! with SIGSTOP, so the hub keeps answering while its idle timer ends the connection. Once the worker gets SIGCONT it
//! finds its connection gone, as its own timer says, and dials again. Where a process can be stopped by a signal.

#![cfg(test)]
#![cfg(unix)]

use std::time::{Duration, Instant};

use protocol::event::{EventBody, SessionEvent, TurnOutcome};

use crate::support::{
    Gate, Stack, assert_gapless, assistant_text, is_alive, read_all, signal, started_pid, wait_for_approval,
    wait_for_turn_end, wait_until,
};

/// More than a request that's answered at once takes, and far less than the hub's idle timer.
const AT_ONCE: Duration = Duration::from_secs(5);

fn hub_logged(stack: &Stack, event: &str) -> usize {
    let log = std::fs::read_to_string(stack.hub_log()).unwrap_or_default();
    log.lines().filter(|line| line.contains(&format!("\"event\":\"{event}\""))).count()
}

/// The worker, stopped until the hub has lost its connection to it, which takes the hub's idle timer, since a worker
/// that's stopped sends no keep-alives.
pub(crate) fn cut_off(stack: &Stack) -> u32 {
    let worker = stack.worker_pid();
    signal(worker, libc::SIGSTOP);
    waiting::thread::until(Duration::from_secs(90), "the hub to lose the worker", || {
        hub_logged(stack, "worker.disconnected") > 0
    });
    worker
}

/// The worker running again, which finds its connection gone, dials, and is carried on with.
pub(crate) fn mended(stack: &Stack, worker: u32) {
    let before = hub_logged(stack, "recovery.worker_connected");
    signal(worker, libc::SIGCONT);
    waiting::thread::until(Duration::from_secs(60), "the worker to be carried on with", || {
        hub_logged(stack, "recovery.worker_connected") > before
    });
}

/// What the person sees at once: how long a request takes, and the result.
fn quickly<T>(what: &str, request: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let answered = request();
    assert!(began.elapsed() < AT_ONCE, "{what} took {:?}", began.elapsed());
    answered
}

fn recorded(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> bool {
    events.iter().any(|event| wanted(&event.body))
}

#[test]
fn prompts_sent_while_the_worker_is_cut_off_are_recorded_at_once_and_reach_the_agent_in_order() {
    let stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let tool = Gate::new(&stack, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let agent = started_pid(&read_all(&client, &session.id)).unwrap();
    let worker = cut_off(&stack);

    let (alpha, _) = quickly("a prompt", || client.session_prompt(&session.id, "say:alpha", None).unwrap());
    let (beta, _) = quickly("a second prompt", || client.session_prompt(&session.id, "say:beta", None).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&stack, worker);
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
    let stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let tool = Gate::new(&stack, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let worker = cut_off(&stack);
    let (waiting, _) = quickly("a prompt", || client.session_prompt(&session.id, "say:never", None).unwrap());

    quickly("a stop", || client.session_cancel(&session.id).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&stack, worker);
    let events = wait_for_turn_end(&client, &session.id, 1);

    let dropped = |b: &EventBody| matches!(b, EventBody::PromptDropped { prompt } if *prompt == waiting);
    assert!(recorded(&meanwhile, dropped), "what waited was taken back at once");
    let cancelled = |b: &EventBody| matches!(b, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. });
    assert!(recorded(&events, cancelled), "the turn was stopped once the worker was back");
    assert!(!assistant_text(&events).contains("never"));
}

#[test]
fn an_approval_answered_while_the_worker_is_cut_off_reaches_the_agent_once_it_is_back() {
    let stack = Stack::start();
    let client = stack.client();
    let (workspace, session) = stack.workspace_planning(&client);
    client.session_prompt(&session.id, "tool:echo x > x.txt", None).unwrap();
    let approval = wait_for_approval(&client, &session.id);
    let worker = cut_off(&stack);

    quickly("an answer", || client.session_decide(&session.id, &approval, protocol::fixtures::allow_once()).unwrap());
    let meanwhile = read_all(&client, &session.id);
    mended(&stack, worker);
    let events = wait_for_turn_end(&client, &session.id, 1);

    assert!(recorded(&meanwhile, |b| matches!(b, EventBody::ApprovalResolved { .. })), "recorded as it's answered");
    assert!(std::path::PathBuf::from(workspace.path.unwrap()).join("x.txt").exists(), "the agent ran what was allowed");
    assert_gapless(&events);
}
