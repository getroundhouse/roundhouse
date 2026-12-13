//! A chat another chat's agent directs names that chat by its chip, in each prompt the agent wrote and in the queue.

#![cfg(test)]

use gpui_kit::{ElementId, TestAppContext};
use protocol::model::{SessionId, SessionStatus, Title};
use spec_screens::directed_chats;
use test_hub::TestHub;

use crate::support::open_on_the_chat;

/// The chat the other directs, in `ledger`, and the directing chat, at work in `harbour`.
fn directed(events: impl FnOnce(&SessionId) -> Vec<protocol::event::EventBody>) -> (TestHub, SessionId, SessionId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let (ledger, harbour) = (hub.workspace(&project, "ledger"), hub.workspace(&project, "harbour"));
    let directing = hub.chat(&harbour, SessionStatus::Running, directed_chats::directing());
    let chat = hub.chat(&ledger, SessionStatus::Idle, events(&directing));
    (hub, directing, chat)
}

#[gpui_kit::test]
fn a_prompt_another_chats_agent_wrote_names_that_chat_as_its_record_does(cx: &mut TestAppContext) {
    let (hub, directing, chat) = directed(directed_chats::directed);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the prompts from the other chat", |ui| !ui.labelled("From Move the parsers").is_empty());

    hub.update_session(&directing, |session| session.title = Title::typed("Split the parsers").ok());

    ui.wait("each to name the chat as it's called now", |ui| {
        !ui.labelled("From Split the parsers").is_empty() && ui.labelled("From Move the parsers").is_empty()
    });
}

#[gpui_kit::test]
fn a_prompt_another_chats_agent_queued_can_be_sent_or_removed_but_not_changed(cx: &mut TestAppContext) {
    let (hub, directing, chat) = directed(|_| Vec::new());
    let queued = directed_chats::queued(&directing);
    let id = |name: &str| ElementId::Name(format!("{name}-{}", queued.client_msg_id).into());
    hub.update_session(&chat, |session| {
        session.queued = vec![queued.clone()];
        session.queue_held = true;
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the queue", |ui| ui.has(id("queued")));

    ui.hover(id("queued"));

    assert!(ui.visible(id("remove-queued")) && ui.visible(id("send-queued")), "removed or sent, as any queued prompt");
    assert!(!ui.has(id("edit-queued")), "only the person's can be changed");
}
