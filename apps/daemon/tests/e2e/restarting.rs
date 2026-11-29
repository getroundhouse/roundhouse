//! What a hub restart does to what waited for a worker the hub couldn't reach, and to what the agent was handed and
//! hadn't read: each goes to the agent once, the queue goes on, and compacting works. The worker is cut off with
//! SIGSTOP, so the hub's idle timer ends its connection, and SIGCONT lets it dial the next hub. The hub is restarted
//! cleanly, as an update restarts it, or killed, as a crash does. Where a process can be stopped by a signal.

#![cfg(test)]
#![cfg(unix)]

use std::time::Duration;

use client_core::Connection;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{SessionId, SessionStatus};

use crate::carrying_on::restart;
use crate::support::{
    Gate, Stack, assistant_text, read_all, signal, started_pid, wait_for_approval, wait_for_turn_end, wait_until,
};

fn hub_logged(stack: &Stack, event: &str) -> usize {
    let log = std::fs::read_to_string(stack.hub_log()).unwrap_or_default();
    log.lines().filter(|line| line.contains(&format!("\"event\":\"{event}\""))).count()
}

fn count(events: &[SessionEvent], wanted: impl Fn(&EventBody) -> bool) -> usize {
    events.iter().filter(|event| wanted(&event.body)).count()
}

fn user_prompts(client: &Connection, id: &SessionId) -> usize {
    count(&read_all(client, id), |b| matches!(b, EventBody::UserPrompt { .. }))
}

/// The hub takes the worker up again, as `recovery.worker_connected` says, after what it had logged before.
fn carried_on_after(stack: &Stack, before: usize) {
    waiting::thread::until(Duration::from_secs(60), "the next hub to carry on with the worker", || {
        hub_logged(stack, "recovery.worker_connected") > before
    });
}

/// A chat whose worker was cut off with its agent on a turn, or idle, and a prompt, `alpha`, sent meanwhile, then a hub
/// that went before the worker was back, and the next hub carrying on with the worker.
struct Restarted {
    stack: Stack,
    client: Connection,
    session: SessionId,
    alpha: protocol::model::Seq,
    tool: Gate,
}

fn restarted(idle: bool, graceful: bool) -> Restarted {
    let mut stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let tool = Gate::new(&stack, "tool");
    if idle {
        client.session_prompt(&session.id, "say:first", None).unwrap();
        wait_for_turn_end(&client, &session.id, 1);
    } else {
        client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
        wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    }
    started_pid(&read_all(&client, &session.id)).unwrap();
    let worker = stack.worker_pid();
    signal(worker, libc::SIGSTOP);
    waiting::thread::until(Duration::from_secs(90), "the hub to lose the worker", || {
        hub_logged(&stack, "worker.disconnected") > 0
    });
    let (alpha, _) = client.session_prompt(&session.id, "say:alpha", None).unwrap();
    drop(client);
    if graceful {
        restart(&mut stack);
    } else {
        stack.kill_hub();
    }
    signal(worker, libc::SIGCONT);
    stack.start_hub();
    carried_on_after(&stack, 0);
    let client = stack.client();
    Restarted { stack, client, session: session.id, alpha, tool }
}

impl Restarted {
    /// Once the agent's turn has ended, if it was on one: the prompt reached the agent once, and the queue and the
    /// agent's compacting work.
    fn assert_the_chat_goes_on(&self) {
        self.tool.open();
        let taken = |prompt| move |b: &EventBody| matches!(b, EventBody::PromptTaken { prompt: p } if *p == prompt);
        wait_until("the agent to take the prompt", || {
            count(&read_all(&self.client, &self.session), taken(self.alpha)) > 0
        });
        wait_until("the chat to be idle", || {
            self.client.session_get(&self.session).unwrap().status == SessionStatus::Idle
        });
        let events = read_all(&self.client, &self.session);
        assert_eq!(count(&events, taken(self.alpha)), 1, "the agent took the prompt once: {events:#?}");
        let dropped = |b: &EventBody| matches!(b, EventBody::PromptDropped { prompt } if *prompt == self.alpha);
        assert_eq!(count(&events, dropped), 0, "and it wasn't dropped");
        assert_eq!(assistant_text(&events).matches("alpha").count(), 1, "and said what it asked once");

        let before = user_prompts(&self.client, &self.session);
        self.client.session_queue(&self.session, "q1".into(), "say:queued").unwrap();
        wait_until("the queue to send its prompt", || user_prompts(&self.client, &self.session) > before);
        wait_until("the queued prompt to be taken", || {
            assistant_text(&read_all(&self.client, &self.session)).ends_with("queued")
        });
        wait_until("the chat to be idle again", || {
            self.client.session_get(&self.session).unwrap().status == SessionStatus::Idle
        });
        self.client.session_compact(&self.session, None).expect("compacting works");
        let _ = &self.stack;
    }
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_a_busy_agent_once_though_the_hub_was_killed() {
    restarted(false, false).assert_the_chat_goes_on();
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_a_busy_agent_once_though_the_hub_restarted_cleanly() {
    restarted(false, true).assert_the_chat_goes_on();
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_an_idle_agent_once_though_the_hub_was_killed() {
    restarted(true, false).assert_the_chat_goes_on();
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_an_idle_agent_once_though_the_hub_restarted_cleanly() {
    restarted(true, true).assert_the_chat_goes_on();
}

/// An approval answered while the worker is cut off, then the hub goes before the worker is back: the next hub finds the
/// answer in the log and the agent still waiting on it, and gives it.
fn answered_then_restarted(graceful: bool) {
    let mut stack = Stack::start();
    let client = stack.client();
    let (workspace, session) = stack.workspace_planning(&client);
    client.session_prompt(&session.id, "tool:echo x > x.txt", None).unwrap();
    let approval = wait_for_approval(&client, &session.id);
    let worker = stack.worker_pid();
    signal(worker, libc::SIGSTOP);
    waiting::thread::until(Duration::from_secs(90), "the hub to lose the worker", || {
        hub_logged(&stack, "worker.disconnected") > 0
    });
    client.session_decide(&session.id, &approval, protocol::fixtures::allow_once()).unwrap();
    drop(client);
    if graceful {
        restart(&mut stack);
    } else {
        stack.kill_hub();
    }
    signal(worker, libc::SIGCONT);
    stack.start_hub();
    carried_on_after(&stack, 0);

    let client = stack.client();
    let events = wait_for_turn_end(&client, &session.id, 1);
    let written = std::path::PathBuf::from(workspace.path.unwrap()).join("x.txt");
    assert!(written.exists(), "the agent was given the answer, and ran what was allowed");
    assert_eq!(count(&events, |b| matches!(b, EventBody::ApprovalResolved { .. })), 1, "{events:#?}");
}

#[test]
fn an_answer_kept_for_the_worker_reaches_the_agent_though_the_hub_was_killed() {
    answered_then_restarted(false);
}

#[test]
fn an_answer_kept_for_the_worker_reaches_the_agent_though_the_hub_restarted_cleanly() {
    answered_then_restarted(true);
}

/// A prompt the agent was handed while its turn ran, and hasn't read, is held by the agent, and the next hub doesn't
/// hand it over again, whichever way the hub went.
fn handed_then_restarted(graceful: bool) {
    let mut stack = Stack::start();
    let client = stack.client();
    let (_, session) = stack.workspace(&client);
    let tool = Gate::new(&stack, "tool");
    client.session_prompt(&session.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&read_all(&client, &session.id)) == "before");
    let (steered, _) = client.session_prompt(&session.id, "say:steered", None).unwrap();
    tool.wait_for_a_prompt();
    drop(client);
    if graceful {
        restart(&mut stack);
    } else {
        stack.kill_hub();
    }
    stack.start_hub();
    carried_on_after(&stack, 0);

    let client = stack.client();
    tool.open();
    let events = wait_for_turn_end(&client, &session.id, 1);
    let taken = |b: &EventBody| matches!(b, EventBody::PromptTaken { prompt } if *prompt == steered);
    assert_eq!(count(&events, taken), 1, "the agent took it once: {events:#?}");
    assert_eq!(assistant_text(&events).matches("steered").count(), 1, "and said what it asked once");
    let given = count(&events, |b| matches!(b, EventBody::UserPrompt { .. }));
    assert_eq!(given, 2, "nothing was recorded again: {events:#?}");
}

#[test]
fn a_prompt_the_agent_was_handed_and_hasnt_read_isnt_handed_over_again_when_the_hub_was_killed() {
    handed_then_restarted(false);
}

#[test]
fn a_prompt_the_agent_was_handed_and_hasnt_read_isnt_handed_over_again_when_the_hub_restarted_cleanly() {
    handed_then_restarted(true);
}
