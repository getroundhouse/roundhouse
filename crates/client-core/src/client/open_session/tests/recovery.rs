use std::time::Duration;

use protocol::client::window::Window;
use protocol::model::{OpenApproval, Seq, Session};
use rrpc::Error;

use super::super::{OpenSession, View};
use super::session;
use super::views::{Server, Stream, around, server};
use crate::Hub;
use crate::session_log::{ChatRetry, RecordedApprovals};

fn open(peer: &Server, chat: &Session, delays: [Duration; 3]) -> OpenSession {
    let hub = Hub::caught_up_on(&peer.connection);
    OpenSession::with_retries(&hub, Some(&peer.connection), &hub.records().unwrap(), chat, View::Own, delays)
}

fn next(peer: &Server) -> Stream {
    peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch")
}

#[test]
fn three_failed_reopens_wait_for_retry_and_keep_the_selected_window() {
    let peer = server(1);
    let open = open(&peer, &session(), [Duration::ZERO; 3]);
    let first = next(&peer);
    first.replace(Window::LATEST, 0, 20, 10, 20);
    waiting::thread::wait("the first window", || open.follow.connected());
    let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
    let outline = peer.outlines.recv_timeout(waiting::LIMIT).expect("an outline watch");

    peer.failures.send(Error::Timeout).unwrap();
    open.move_window(around(6));
    for _ in 0..3 {
        let stream = next(&peer);
        assert_eq!(stream.initial, around(6));
        assert_eq!(open.version().retry(), None);
        stream.updates.send(Err(Error::Timeout)).unwrap();
    }
    waiting::thread::wait("Retry offered", || open.version().retry() == Some(ChatRetry::Available));
    waiting::thread::wait("all sibling watches stopped", || {
        first.updates.is_disconnected() && records.is_disconnected() && outline.is_disconnected()
    });
    assert_eq!(open.version().row_of(Seq::new(20)), Some(9));
    assert!(open.take_errors().is_empty());

    open.move_window(around(9));
    open.retry();
    open.retry();
    let retry = next(&peer);
    assert_eq!(retry.initial, around(9));
    assert_eq!(open.version().retry(), Some(ChatRetry::Reconnecting));
    retry.replace(retry.initial, 0, 9, 3, 20);
    waiting::thread::wait("the requested rows caught up", || open.version().retry().is_none());
    assert_eq!(open.version().row_of(Seq::new(9)), Some(2));
    assert!(peer.follows.is_empty());
}

#[test]
fn a_shared_retry_budget_resets_only_after_all_the_reads_catch_up() {
    let peer = server(1);
    let seq = Seq::new(9);
    let session = Session { open_approvals: vec![OpenApproval { seq, approval_id: "z".into() }], ..session() };
    let wanted = RecordedApprovals::of(&session);
    let open = open(&peer, &session, [Duration::ZERO; 3]);

    let mut stream = next(&peer);
    for _ in 0..2 {
        let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
        let outline = peer.outlines.recv_timeout(waiting::LIMIT).expect("an outline watch");
        records.send(Err(Error::Overloaded)).unwrap();
        waiting::thread::wait("cancelled the other two watches", || {
            stream.updates.is_disconnected() && outline.is_disconnected()
        });

        stream = next(&peer);
        let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
        let outline = peer.outlines.recv_timeout(waiting::LIMIT).expect("an outline watch");
        outline.send(Err(Error::Unavailable)).unwrap();
        waiting::thread::wait("cancelled the other two watches", || {
            stream.updates.is_disconnected() && records.is_disconnected()
        });

        stream = next(&peer);
        let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
        let outline = peer.outlines.recv_timeout(waiting::LIMIT).expect("an outline watch");
        stream.updates.send(Err(Error::Timeout)).unwrap();
        waiting::thread::wait("cancelled both metadata watches", || {
            outline.is_disconnected() && records.is_disconnected()
        });

        stream = next(&peer);
        stream.replace(stream.initial, 0, 20, 10, 20);
        waiting::thread::wait("all the reads arrived", || open.follow.connected());
        assert_eq!(open.version().retry(), None);
        assert_eq!(open.version().open_approvals(&wanted).len(), 1);
        assert!(open.take_errors().is_empty());
    }
}

#[test]
fn a_failed_approval_read_is_repeated_on_the_same_hub_connection() {
    let peer = server(1);
    let seq = Seq::new(9);
    let session = Session { open_approvals: vec![OpenApproval { seq, approval_id: "z".into() }], ..session() };
    let wanted = RecordedApprovals::of(&session);
    peer.failures.send(Error::Timeout).unwrap();
    let open = open(&peer, &session, [Duration::ZERO; 3]);
    waiting::thread::wait("the request arrived", || open.version().open_approvals(&wanted).len() == 1);
    assert_eq!(peer.approvals.try_iter().collect::<Vec<_>>(), [seq, seq]);
    assert!(open.take_errors().is_empty());
}

#[test]
fn deleting_the_chat_cancels_sibling_watches_without_retrying() {
    let peer = server(1);
    let open = open(&peer, &session(), [Duration::ZERO; 3]);
    let stream = next(&peer);
    let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
    let outline = peer.outlines.recv_timeout(waiting::LIMIT).expect("an outline watch");
    records.send(Err(Error::Expired)).unwrap();
    waiting::thread::wait("all watches dropped", || outline.is_disconnected() && stream.updates.is_disconnected());
    assert!(open.take_errors().is_empty());
    assert!(open.version().retry().is_none());
    assert!(!open.follow.connected());
}

#[test]
fn a_new_hub_connection_interrupts_backoff_at_the_most_recent_window() {
    let peer = server(1);
    let open = open(&peer, &session(), [Duration::from_secs(60); 3]);
    let stream = next(&peer);
    let records = peer.records.recv_timeout(waiting::LIMIT).expect("a record watch");
    stream.updates.send(Err(Error::Timeout)).unwrap();
    waiting::thread::wait("started waiting", || records.is_disconnected());

    let replacement = server(2);
    open.move_window(around(11));
    open.follow.reconnect(&replacement.connection);
    let resumed = next(&replacement);
    assert_eq!(resumed.initial, around(11));
    resumed.replace(resumed.initial, 0, 11, 4, 20);
    waiting::thread::wait("replacement caught up", || open.follow.connected());
    assert!(peer.follows.is_empty());
    assert_eq!(open.version().row_of(Seq::new(11)), Some(3));
    assert_eq!(open.version().retry(), None);
}
