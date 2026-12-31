//! Each test's hub holds back its records on a new connection until the test lets them go.

#![cfg(test)]

use gpui_kit::TestAppContext;
use mobile::MobileApp;
use protocol::client::chat_lists::ChatList;
use protocol::client::chats::{ChatRefusal, ChatsClient};
use protocol::client::startup::Startup;
use protocol::fixtures::chat_row;
use protocol::model::{ChatId, Title};
use test_hub::events::{first_turn, text, user_prompt};
use test_hub::{SUBMIT, TestHub, Turn};

use crate::support::{Phone, TIMEOUT, a_workspace};

const ENSURE_OPEN: &str = "Chats.ensure_open";

#[gpui_kit::test]
fn a_prompt_sent_while_a_new_connection_catches_up_comes_back_to_the_composer(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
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
    let workspace = a_workspace(&hub);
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

#[gpui_kit::test]
fn workspace_start_news_opens_the_receiving_chat_before_the_list_and_a_deleted_chat_gives_way(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = a_workspace(&hub);
    let (_, receiver) = test_hub::starts::delivered(&hub, &source.id);
    let workspace = hub.meta(&receiver).workspace_id;
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    let link = "news-subject/prompt/follow:parser:1";
    phone.wait("the prompt’s destination", |phone| phone.has(link));
    let newer = hub.chat(&workspace, Turn::Idle, Vec::new());
    // The first list lacks the linked chat, and nothing follows until a chat changes.
    let first = ChatList { workspace_id: workspace, chats: vec![chat_row(newer.as_str())] };
    let list = hub.wire().hold_seven_replies("Chats.list", first);
    phone.tap(link);
    phone.wait("the linked chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
    list.let_go();
    // The menu lists the chats there were when it opened.
    phone.wait("the other chat in the menu", |phone| {
        phone.tap("chats");
        phone.has_control("Untitled")
    });
    assert_eq!(phone.chat_shown().as_ref(), Some(&receiver));
    phone.choose("Untitled");
    phone.wait("the other chat, from the list", |phone| phone.chat_shown().as_ref() == Some(&newer));

    let other = hub.connect("desktop").unwrap();
    other.send(|api: ChatsClient| api.close(newer.clone(), false)).wait().unwrap().unwrap();
    phone.wait("the chat that's left", |phone| phone.chat_shown().as_ref() == Some(&receiver));
    assert_eq!(phone.chat_says(), None);
}

#[gpui_kit::test]
fn a_message_waits_while_its_chat_cant_be_read_or_another_is_opening(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let other = hub.chat(&workspace.id, Turn::Idle, Vec::new());
    hub.set_title(&other, Title::tidied("Another"));
    hub.advance_clock(1);
    let chat = hub.chat(&workspace.id, Turn::Idle, Vec::new());
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.type_into("composer", "half typed");
    for (method, says) in [("Chats.meta", "Couldn't open the chat"), ("ChatDrafts.composer", "Couldn't load the draft")]
    {
        let failing = hub.wire().omit_seven(method);
        phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
        phone.wait(says, |phone| phone.chat_says().is_some_and(|said| said.starts_with(says)));
        assert_eq!(phone.chat_shown().as_ref(), Some(&chat));
        assert!(!phone.send_enabled());

        failing.store(false, std::sync::atomic::Ordering::Relaxed);
        phone.cx.update(|cx| phone.app.update(cx, MobileApp::connect_again));
        phone.wait("the message, ready to send", Phone::send_enabled);
        assert_eq!(phone.typed(), "half typed");
    }

    let opening = hub.wire().hold_seven_requests("Chats.meta");
    phone.tap("chats");
    phone.choose("Another");
    phone.wait("the other chat to be asked for", |_| opening.held() > 0);
    assert_eq!(phone.chat_shown().as_ref(), Some(&chat));
    assert!(!phone.send_enabled());
    opening.let_go();
    phone.wait("the other chat", |phone| phone.chat_shown().as_ref() == Some(&other));
    assert_eq!(phone.typed(), "");
}

#[gpui_kit::test]
fn a_hub_that_s_updating_shows_how_far_it_has_got_until_it_can_show_its_workspaces(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let (finish, finished) = flume::bounded::<()>(1);
    let dial = hub.connector_with_seven();
    let mut phone = Phone::open_connecting(cx, move |introduction| {
        introduction.starting.as_ref().unwrap().hear(&Startup::UpdatingDatabase { percent: 43 });
        let _ = finished.recv();
        dial(introduction)
    });
    let updating = |phone: &mut Phone<'_>| phone.has_control("Updating hub") && phone.has("connection-stage");
    phone.wait("the update", updating);
    finish.send(()).unwrap();

    let row = gpui_kit::ElementId::Name(format!("workspace-{workspace}").into());
    phone.wait("the workspaces", |phone| phone.has(row.clone()) && phone.is_connected());
    assert!(!phone.has("connection-stage"));
}
