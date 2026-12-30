//! Each test's hub holds back its records on a new connection until the test lets them go.

#![cfg(test)]

use gpui_kit::TestAppContext;
use mobile::MobileApp;
use protocol::client::chats::ChatRefusal;
use protocol::model::ChatId;
use test_hub::events::{first_turn, text, user_prompt};
use test_hub::{SUBMIT, TestHub, Turn};

use crate::support::{Phone, TIMEOUT};

const ENSURE_OPEN: &str = "Chats.ensure_open";

#[gpui_kit::test]
fn a_prompt_sent_while_a_new_connection_catches_up_comes_back_to_the_composer(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let ws_id = hub.workspace(&project, "ledger");
    hub.chat(&ws_id, Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let workspace = hub.workspace_record(&ws_id);
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    held.hold();
    phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
    waiting::thread::until(TIMEOUT, "the new connection's list to be held", || held.held() > 0);

    phone.send("say:after");

    phone.wait("the prompt back in the composer", |phone| phone.typed() == "say:after");
    assert_eq!(phone.chat_says().as_deref(), Some("Tried to send that, but the hub didn't respond."));
    assert_eq!(asked.count(SUBMIT), 0, "nothing was sent");
    held.let_go();
    phone.wait("the phone to be connected again", |phone| phone.is_connected());
}

#[gpui_kit::test]
fn a_refused_chat_is_asked_for_again_after_the_new_connection_gets_a_fresh_chat_list(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let id = hub.workspace(&project, "ledger");
    let workspace = hub.workspace_record(&id);
    let asked = hub.asked();
    let refused: Result<ChatId, _> = Err(ChatRefusal::Conflict("couldn't open chat".into()));
    hub.wire().respond_seven(ENSURE_OPEN, refused);
    let mut phone = Phone::open_on(cx, &hub);
    let row = gpui_kit::ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());
    phone.tap(row);
    phone.wait("the chat, refused", |phone| phone.chat_says().is_some_and(|said| said.starts_with("Couldn't open")));
    let before = asked.count(ENSURE_OPEN);
    let held = hub.wire().hold_seven_requests("Chats.list");

    phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
    phone.wait("the new connection's chat list to be held", |_| held.held() > 0);
    assert_eq!(asked.count(ENSURE_OPEN), before, "asked while the connection catches up");
    held.let_go();

    phone.wait("the chat, asked for again", |_| asked.count(ENSURE_OPEN) > before);
}
