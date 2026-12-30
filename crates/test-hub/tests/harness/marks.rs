#![cfg(test)]

use client_core::marking::Mark;
use client_core::{ClientError, Hub};
use protocol::client::ErrorCode;
use protocol::client::chat_lists::ChatRow;
use protocol::model::{Seq, WorkspaceId};
use test_hub::{TestHub, Turn};

const READ: &str = "Chats.mark_read";
const UNREAD: &str = "Chats.mark_unread";

fn replied(hub: &TestHub, workspace: &WorkspaceId) -> ChatRow {
    use test_hub::events::{first_turn, replied, text, user_prompt};
    let events = first_turn(user_prompt("Hi"), [text("reply", "Hello"), replied("Hello", 2, 0.01)]);
    let id = hub.chat(workspace, Turn::Idle, events);
    hub.unread(&id);
    hub.chat_row(&id).1
}

#[test]
fn mark_unread_waits_for_the_workspace_read_to_reach_the_second_chat() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("maple"), "elm");
    let first = replied(&hub, &workspace);
    let second = replied(&hub, &workspace);
    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let other = hub.chat(&workspace, Turn::Idle, vec![]);
    let held = hub.wire().hold_seven_requests(READ);
    let read = Mark::Read.chats(&app, vec![first.clone(), second.clone()]);
    waiting::thread::wait("the first workspace read", || held.held() == 1);

    let unread = Mark::Unread.chat(&app, &second);
    assert!(!app.is_sending(&second.id));
    Mark::Unread.chat(&app, &hub.chat_row(&other).1).wait().unwrap();
    assert_eq!(hub.asked().count(UNREAD), 1, "only the other chat can go ahead");
    held.let_go();
    read.wait().unwrap();
    unread.wait().unwrap();

    assert!(!hub.chat_row(&first.id).1.unread());
    let saved = hub.chat_row(&second.id).1;
    assert_eq!(saved.read_seq, Seq::new(3));
    assert!(saved.unread());
    assert_eq!((hub.asked().count(READ), hub.asked().count(UNREAD)), (2, 2));
}

#[test]
fn the_feed_shows_each_mark_even_if_its_call_disconnects() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("maple"), "elm");
    let chat = replied(&hub, &workspace);
    let id = chat.id.clone();
    let connect = hub.connector_with_seven();
    let client = connect(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let feed = app.chat_meta(&id);
    waiting::thread::wait("initial list", || feed.fresh().unwrap().is_some());

    for (method, mark) in [(READ, Mark::Read), (UNREAD, Mark::Unread)] {
        hub.wire().disconnect_after_next_seven(method);
        assert!(matches!(mark.chat(&app, &chat).wait(), Err(ClientError::Rpc(rrpc::Error::Disconnected))));
        waiting::thread::wait("the new read position", || {
            feed.fresh().unwrap().is_some_and(|s| s.unread() == (mark == Mark::Unread))
        });
    }

    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    app.commands().finished().recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!((hub.asked().count(READ), hub.asked().count(UNREAD)), (1, 1));
}

#[test]
fn marks_require_seven_and_report_a_missing_chat() {
    let hub = TestHub::new();
    let id = "gone".into();
    let control = hub.connector()(&"control".into()).unwrap();
    assert!(control.chat_mark_read(&id, Seq::FIRST).unwrap_err().is_unsupported());
    assert!(control.chat_mark_unread(&id).unwrap_err().is_unsupported());

    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    for answer in [client.chat_mark_read(&id, Seq::FIRST), client.chat_mark_unread(&id)] {
        assert!(matches!(answer, Err(ClientError::Api(e)) if e.code == ErrorCode::NotFound));
    }
}
