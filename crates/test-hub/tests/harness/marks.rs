#![cfg(test)]

use std::time::Duration;

use client_core::marking::Mark;
use client_core::{ClientError, Hub};
use protocol::client::ErrorCode;
use protocol::model::{Seq, Session, SessionStatus, WorkspaceId};
use test_hub::TestHub;

const READ: &str = "ReadMarks.mark_read";
const UNREAD: &str = "ReadMarks.mark_unread";
const WAIT: Duration = Duration::from_secs(5);

fn replied(hub: &TestHub, workspace: &WorkspaceId) -> Session {
    let id = hub.chat(workspace, SessionStatus::Idle, vec![]);
    hub.update_session(&id, |s| {
        s.reply_seq = Seq::new(4);
        s.last_seq = s.reply_seq;
    })
}

#[test]
fn mark_unread_waits_for_the_workspace_read_to_reach_the_second_chat() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("maple"), "elm");
    let first = replied(&hub, &workspace);
    let second = replied(&hub, &workspace);
    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let other = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let held = hub.wire().hold_seven_requests(READ);
    let read = Mark::Read.chats(&app, vec![first.clone(), second.clone()]);
    waiting::thread::until(WAIT, "the first workspace read", || held.held() == 1);

    let unread = Mark::Unread.chat(&app, &second);
    assert!(!app.is_sending(&second.id));
    Mark::Unread.chat(&app, &hub.session(&other).unwrap()).wait().unwrap();
    assert_eq!(hub.asked().count(UNREAD), 1, "only the other chat can go ahead");
    held.let_go();
    read.wait().unwrap();
    unread.wait().unwrap();

    assert!(!hub.session(&first.id).unwrap().unread());
    let saved = hub.session(&second.id).unwrap();
    assert_eq!(saved.read_seq, Seq::new(3));
    assert!(saved.unread());
    assert_eq!((hub.asked().count(READ), hub.asked().count(UNREAD)), (2, 2));
}

#[test]
fn the_feed_shows_each_mark_even_if_its_reply_is_lost() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("maple"), "elm");
    let chat = replied(&hub, &workspace);
    let id = chat.id.clone();
    let connect = hub.connector_with_seven();
    let client = connect(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let feed = app.records().unwrap();
    waiting::thread::until(WAIT, "initial list", || feed.connected());

    for (method, mark) in [(READ, Mark::Read), (UNREAD, Mark::Unread)] {
        hub.wire().lose_next_seven_reply(method);
        assert!(matches!(mark.chat(&app, &chat).wait(), Err(ClientError::Disconnected)));
        waiting::thread::until(WAIT, "the change on the session feed", || {
            feed.snapshot().session(&id).is_some_and(|s| s.unread() == (mark == Mark::Unread))
        });
    }

    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    app.commands().finished().recv_timeout(WAIT).unwrap();
    assert_eq!((hub.asked().count(READ), hub.asked().count(UNREAD)), (1, 1));
}

#[test]
fn marks_require_seven_and_report_a_missing_chat() {
    let hub = TestHub::new();
    let id = "gone".into();
    let control = hub.connect("control").unwrap();
    assert!(control.session_mark_read(&id, Seq::FIRST).unwrap_err().is_unsupported());
    assert!(control.session_mark_unread(&id).unwrap_err().is_unsupported());

    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    for answer in [client.session_mark_read(&id, Seq::FIRST), client.session_mark_unread(&id)] {
        assert!(matches!(answer, Err(ClientError::Api(e)) if e.code == ErrorCode::NotFound));
    }
}
