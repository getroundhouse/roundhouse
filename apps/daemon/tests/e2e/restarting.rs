//! The worker is cut off with SIGSTOP, so the hub's idle timer ends its connection, and SIGCONT lets it dial the next
//! hub. Where a process can be stopped by a signal.

#![cfg(test)]
#![cfg(unix)]

use client_core::Connection;
use protocol::event::EventBody;
use protocol::model::{ChatId, Seq};

use crate::carrying_on::{count, restart};
use crate::support::{Gate, TestDaemon, assistant_text, hub_logged, signal, wait_for_approval, wait_until};

fn user_prompts(daemon: &TestDaemon, id: &ChatId) -> usize {
    count(&daemon.events(id), |b| matches!(b, EventBody::UserPrompt { .. }))
}

fn quick_to_find_one_gone() -> TestDaemon {
    TestDaemon::start_with(vec![worker::Timers::QUICK_TO_FIND_ONE_GONE.env()])
}

/// Starts the hub again once the last has gone, and returns once it carries on with the worker.
fn next_hub(daemon: &mut TestDaemon) -> Connection {
    daemon.start_hub();
    waiting::thread::wait("the next hub to carry on with the worker", || {
        hub_logged(daemon, "workspace_worker.connected_again") > 0
    });
    daemon.client()
}

/// The chat goes on as any other: its agent takes `alpha` once, then what's queued, and then compacts.
fn assert_the_chat_goes_on(daemon: &TestDaemon, client: &Connection, chat: &ChatId, alpha: Seq) {
    let taken = |b: &EventBody| matches!(b, EventBody::PromptTaken { prompt } if *prompt == alpha);
    wait_until("the agent to take the prompt", || count(&daemon.events(chat), taken) > 0);
    let idle =
        || test_hub::listed_chat(client, chat).activity.status == protocol::client::chat_controls::ChatStatus::Idle;
    wait_until("the chat to be idle", idle);
    let events = daemon.events(chat);
    assert_eq!(count(&events, taken), 1, "the agent took the prompt once: {events:#?}");
    let dropped = |b: &EventBody| matches!(b, EventBody::PromptDropped { prompt } if *prompt == alpha);
    assert_eq!(count(&events, dropped), 0, "and it wasn't dropped");
    assert_eq!(assistant_text(&events).matches("alpha").count(), 1, "and said what it asked once");

    let before = user_prompts(daemon, chat);
    client.chat_queue(chat, "q1".into(), "say:queued").unwrap();
    wait_until("the queue to send its prompt", || user_prompts(daemon, chat) > before);
    wait_until("the queued prompt to be taken", || assistant_text(&daemon.events(chat)).ends_with("queued"));
    wait_until("the chat to be idle again", idle);
    client
        .send(|api: protocol::client::prompts::PromptsClient| {
            api.compact(chat.clone(), client_core::new_message_id(), None)
        })
        .wait()
        .unwrap()
        .expect("compacting works");
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_a_busy_agent_once_though_the_hub_was_killed() {
    let mut daemon = quick_to_find_one_gone();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.chat_prompt(&chat.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&daemon.events(&chat.id)) == "before");
    let worker = crate::cut_off::cut_off(&daemon);
    let alpha = client.chat_prompt(&chat.id, "say:alpha", None).unwrap();
    drop(client);

    daemon.kill_hub();
    signal(worker, libc::SIGCONT);
    let client = next_hub(&mut daemon);

    tool.open();
    assert_the_chat_goes_on(&daemon, &client, &chat.id, alpha);
}

#[test]
fn a_prompt_waiting_for_the_worker_reaches_an_idle_agent_once_though_the_hub_restarted_cleanly() {
    let mut daemon = quick_to_find_one_gone();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    crate::support::prompt_and_wait(&client, &chat.id, "say:first");
    let worker = crate::cut_off::cut_off(&daemon);
    let alpha = client.chat_prompt(&chat.id, "say:alpha", None).unwrap();
    drop(client);

    restart(&mut daemon);
    signal(worker, libc::SIGCONT);
    let client = next_hub(&mut daemon);

    assert_the_chat_goes_on(&daemon, &client, &chat.id, alpha);
}

/// Answered while the worker is cut off, so the next hub finds the answer in the log and the agent still waiting on it.
#[test]
fn an_answer_kept_for_the_worker_reaches_the_agent_though_the_hub_restarted_cleanly() {
    let mut daemon = quick_to_find_one_gone();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace_planning(&client);
    client.chat_prompt(&chat.id, "tool:echo x > x.txt", None).unwrap();
    let approval = wait_for_approval(&client, &chat.id);
    let worker = crate::cut_off::cut_off(&daemon);
    crate::support::answer_approval(&client, &chat.id, &approval, protocol::fixtures::allow_once()).unwrap();
    drop(client);

    restart(&mut daemon);
    signal(worker, libc::SIGCONT);
    let client = next_hub(&mut daemon);

    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    let written = std::path::PathBuf::from(workspace.path.unwrap()).join("x.txt");
    assert!(written.exists(), "the agent was given the answer, and ran what was allowed");
    assert_eq!(count(&events, |b| matches!(b, EventBody::ApprovalResolved { .. })), 1, "{events:#?}");
}

/// The agent holds a prompt it was handed and hasn't read, so the next hub doesn't hand it over again.
#[test]
fn a_prompt_the_agent_was_handed_and_hasnt_read_isnt_handed_over_again_when_the_hub_was_killed() {
    let mut daemon = quick_to_find_one_gone();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    client.chat_prompt(&chat.id, &format!("say:before; hang-until:{tool}; say:after"), None).unwrap();
    wait_until("the agent to start its tool", || assistant_text(&daemon.events(&chat.id)) == "before");
    let steered = client.chat_prompt(&chat.id, "say:steered", None).unwrap();
    tool.wait_for_a_prompt();
    drop(client);

    daemon.kill_hub();
    let client = next_hub(&mut daemon);

    tool.open();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    let taken = |b: &EventBody| matches!(b, EventBody::PromptTaken { prompt } if *prompt == steered);
    assert_eq!(count(&events, taken), 1, "the agent took it once: {events:#?}");
    assert_eq!(assistant_text(&events).matches("steered").count(), 1, "and said what it asked once");
    let given = count(&events, |b| matches!(b, EventBody::UserPrompt { .. }));
    assert_eq!(given, 2, "nothing was recorded again: {events:#?}");
}
