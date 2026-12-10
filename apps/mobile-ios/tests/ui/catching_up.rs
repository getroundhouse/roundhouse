//! Each test's fake hub holds back its records on a new connection until the test lets them go.

#![cfg(test)]

use gpui_kit::TestAppContext;
use mobile::MobileApp;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::SessionStatus;
use test_hub::World;
use test_hub::events::{first_turn, text, user_prompt};

use crate::support::{Phone, TIMEOUT};

#[gpui_kit::test]
fn a_prompt_sent_while_a_new_connection_catches_up_comes_back_to_the_composer(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let workspace = world.workspaces.iter().find(|w| w.id == workspace).unwrap().clone();
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let (hub, mut phone) = Phone::on_a_fake_hub(cx, world);
    hub.wire().refuse(
        |req| matches!(req, ClientRequest::SessionEnsure(_)),
        ApiError::new(ErrorCode::Unavailable, "couldn't open chat"),
    );
    phone.open_chat(&workspace);
    held.hold();
    phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
    waiting::thread::until(TIMEOUT, "the new connection's list to be held", || held.held() > 0);

    phone.send("say:after");

    phone.wait("the prompt back in the composer", |phone| phone.typed() == "say:after");
    assert_eq!(phone.chat_says().as_deref(), Some("Couldn't send that: the connection to the hub was lost"));
    assert_eq!(asked.count("session_send"), 0, "nothing was sent");
    held.let_go();
    phone.wait("the phone to be connected again", |phone| phone.is_connected());
}

/// It isn't asked for while the connection is still catching up.
#[gpui_kit::test]
fn a_chat_that_couldn_t_be_found_is_asked_for_again_once_a_new_connection_has_caught_up(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let id = world.workspace(&repo, "ledger");
    let workspace = world.workspaces.iter().find(|w| w.id == id).unwrap().clone();
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let (hub, mut phone) = Phone::on_a_fake_hub(cx, world);
    hub.wire().refuse(
        |req| matches!(req, ClientRequest::SessionEnsure(_)),
        ApiError::new(ErrorCode::Unavailable, "couldn't open chat"),
    );
    let row = gpui_kit::ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());
    phone.tap(row);
    phone.wait("the chat, refused", |phone| phone.chat_says().is_some_and(|said| said.starts_with("Couldn't open")));
    let before = asked.count("session_ensure");
    held.hold();

    phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
    waiting::thread::until(TIMEOUT, "the new connection's list to be held", || held.held() > 0);
    phone.frame();
    assert_eq!(asked.count("session_ensure"), before, "asked while the connection catches up");
    held.let_go();

    phone.wait("the chat, asked for again", |_| asked.count("session_ensure") > before);
}
