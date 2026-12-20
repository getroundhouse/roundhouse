use client_core::Connection;
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::SessionId;

use super::{Gate, read_all, wait_for_turn_end, wait_until};

/// A chat can show Running before delivery. Wait for the agent to take this prompt so the
/// server change happens during its turn. Opening the gate lets it make the call.
pub(crate) fn hold_before(client: &Connection, chat: &SessionId, gate: &Gate, call: &str) {
    let (sent, _) = client.session_prompt(chat, &format!("hang-until:{gate}; {call}"), None).unwrap();
    wait_until("the agent to take the prompt", || {
        read_all(client, chat)
            .iter()
            .any(|event| matches!(event.body, EventBody::PromptTaken { prompt } if prompt == sent))
    });
}

pub(crate) fn wait_for_tool(client: &Connection, session_id: &SessionId) {
    wait_until("a tool to start", || {
        read_all(client, session_id).iter().any(|e| {
            matches!(&e.body, EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Call { .. })))
        })
    });
}

pub(crate) fn results(events: &[SessionEvent]) -> Vec<(String, bool)> {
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
pub(crate) fn run(client: &Connection, chat: &SessionId, script: &str, turn: usize) -> Vec<(String, bool)> {
    client.session_prompt(chat, script, None).unwrap();
    let events = wait_for_turn_end(client, chat, turn);
    let since = events.iter().rposition(|event| matches!(event.body, EventBody::UserPrompt { .. })).unwrap();
    results(&events[since..])
}
