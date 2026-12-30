#![cfg(test)]

use protocol::event::EventBody;
use protocol::model::ChatId;
use test_hub::events::{text, turn, user_prompt};
use test_hub::{TestHub, Turn};

pub(super) fn sidebar_exchange() -> Vec<EventBody> {
    let mut events = Vec::new();
    turn(&mut events, user_prompt("change the sidebar"), [text("a", "Okay")]);
    events
}

pub(super) fn sidebar_chat(hub: &TestHub) -> ChatId {
    hub.chat(&hub.workspace(&hub.project("signals"), "oak"), Turn::Idle, sidebar_exchange())
}

/// Searching for “sidebar” puts the current workspace first and the one with two matching prompts second.
pub(super) fn two_matching_chats(hub: &TestHub) -> (ChatId, ChatId) {
    let project = hub.project("signals");
    let mut events = sidebar_exchange();
    turn(&mut events, user_prompt("move the sidebar"), [text("b", "Done")]);
    let other = hub.chat(&hub.workspace(&project, "oak"), Turn::Idle, events);
    let mut events = Vec::new();
    turn(&mut events, user_prompt("hide the sidebar"), [text("c", "Done")]);
    let current = hub.chat(&hub.workspace(&project, "maple"), Turn::Idle, events);
    (current, other)
}
