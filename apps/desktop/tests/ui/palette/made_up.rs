#![cfg(test)]

use protocol::event::EventBody;
use protocol::model::{SessionId, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{text, turn, user_prompt};

pub(super) fn sidebar_exchange() -> Vec<EventBody> {
    let mut events = Vec::new();
    turn(&mut events, user_prompt("change the sidebar"), [text("a", "Okay")]);
    events
}

pub(super) fn sidebar_chat(hub: &TestHub) -> SessionId {
    hub.chat(&hub.workspace(&hub.project("signals"), "oak"), SessionStatus::Idle, sidebar_exchange())
}

/// Searching for “sidebar” puts the current workspace first and the one with two matching prompts second.
pub(super) fn two_matching_chats(hub: &TestHub) -> (SessionId, SessionId) {
    let project = hub.project("signals");
    let mut events = sidebar_exchange();
    turn(&mut events, user_prompt("move the sidebar"), [text("b", "Done")]);
    let other = hub.chat(&hub.workspace(&project, "oak"), SessionStatus::Idle, events);
    let mut events = Vec::new();
    turn(&mut events, user_prompt("hide the sidebar"), [text("c", "Done")]);
    let current = hub.chat(&hub.workspace(&project, "maple"), SessionStatus::Idle, events);
    (current, other)
}
