use client_core::Connection;
#[cfg(unix)]
use protocol::computer::{Answer, ComputerAccessClient};
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::model::ChatId;

#[cfg(unix)]
use super::approvals::wait_for_approval;
use super::{Gate, TestDaemon, wait_until};

/// A chat can show Running before delivery. Wait for the agent to take this prompt so the
/// server change happens during its turn. Opening the gate lets it make the call.
pub(crate) fn hold_before(daemon: &TestDaemon, client: &Connection, chat: &ChatId, gate: &Gate, call: &str) {
    let sent = client.chat_prompt(chat, &format!("hang-until:{gate}; {call}"), None).unwrap();
    wait_until("the agent to take the prompt", || {
        daemon
            .events(chat)
            .iter()
            .any(|event| matches!(event.body, EventBody::PromptTaken { prompt } if prompt == sent))
    });
}

pub(crate) fn wait_for_tool(daemon: &TestDaemon, chat_id: &ChatId) {
    wait_until("a tool to start", || {
        daemon.events(chat_id).iter().any(|e| {
            matches!(&e.body, EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Call { .. })))
        })
    });
}

pub(crate) fn results(events: &[ChatEvent]) -> Vec<(String, bool)> {
    let blocks = events.iter().filter_map(|event| match &event.body {
        EventBody::AgentUser { blocks, .. } => Some(blocks),
        _ => None,
    });
    blocks
        .flatten()
        .filter_map(|block| match block {
            ContentBlock::CallResult { output, is_error, .. } => {
                Some((client_core::calls::typed::output(output), *is_error))
            }
            _ => None,
        })
        .collect()
}

/// Returns once it's the `turn`th turn to end.
pub(crate) fn run(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &ChatId,
    script: &str,
    turn: usize,
) -> Vec<(String, bool)> {
    client.chat_prompt(chat, script, None).unwrap();
    ended(daemon, client, chat, turn)
}

/// The worker checks the turn at the start of the HTTP request. The fake CLI can reach
/// the socket before the worker has read the turn start from the CLI's output.
#[cfg(unix)]
pub(crate) fn ask_computer(daemon: &TestDaemon, client: &Connection, chat: &ChatId, script: &str, turn: usize) {
    let gate = Gate::new(daemon, &format!("computer-{turn}"));
    client.chat_prompt(chat, &format!("request-until:{gate}; {script}"), None).unwrap();
    wait_until("the worker to report the turn", || test_hub::listed_chat(client, chat).activity.turn.is_some());
    gate.open();
}

/// As [`run`], for a script whose one call asks a person about a computer, who gives `answer`.
#[cfg(unix)]
pub(crate) fn run_asking(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &ChatId,
    (script, turn): (&str, usize),
    answer: Answer,
) -> Vec<(String, bool)> {
    ask_computer(daemon, client, chat, script, turn);
    answer_computer(daemon, client, chat, answer);
    ended(daemon, client, chat, turn)
}

/// Waits for the chat's agent to ask about a computer, and answers.
#[cfg(unix)]
pub(crate) fn answer_computer(daemon: &TestDaemon, client: &Connection, chat: &ChatId, answer: Answer) {
    let id = wait_for_approval(client, chat);
    let access = ComputerAccessClient::new(client.application_client().unwrap());
    daemon.runtime().block_on(async { access.decide(chat.clone(), id, answer).await }).unwrap().unwrap();
}

/// What the calls since the last prompt came to, once the `turn`th turn has ended.
pub(crate) fn ended(daemon: &TestDaemon, client: &Connection, chat: &ChatId, turn: usize) -> Vec<(String, bool)> {
    let events = daemon.wait_for_turn_end(client, chat, turn);
    let since = events.iter().rposition(|event| matches!(event.body, EventBody::UserPrompt { .. })).unwrap();
    results(&events[since..])
}
