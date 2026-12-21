#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, HelloReply, HubFrame, HubNotice, ReplyOutcome,
    subscriptions,
};
use protocol::terminal::Typed;

use super::*;
use crate::stand_in_hub::{self, Does, StandIn};

#[test]
fn a_reply_this_client_cannot_read_fails_the_call_rather_than_hanging() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let unreadable = r#"{"frame":"reply","id":2,"response":{"result":"from_a_newer_hub"}}"#;
    StandIn::of_build("older").listen(&socket, |_| Does::Writes(unreadable.to_string()));
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();

    let (finished, outcome) = flume::bounded(1);
    std::thread::spawn(move || finished.send(client.hub_status()));
    let outcome = outcome.recv_timeout(Duration::from_secs(10)).expect("the call hung");

    assert!(matches!(outcome, Err(ClientError::Unexpected(_))), "{outcome:?}");
}

#[test]
fn a_reply_of_another_kind_than_its_request_names_fails_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), |_| {
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Ok)))
    });

    let got = client.workspace_setup_log(&"w".into());

    assert!(matches!(got, Err(ClientError::Unexpected(_))), "{got:?}");
    client.session_cancel(&"s".into()).unwrap();
}

fn start_hub_that_floods_a_subscription(socket: &Path) -> flume::Receiver<ClientRequest> {
    stand_in_hub::listen(socket, |request| {
        let ClientRequest::Subscribe(subscribe) = request else { return Does::Nothing };
        stand_in_hub::subscribed(&subscribe, |subscription_id, _| {
            let notice = HubFrame::Notice { subscription_id, notice: HubNotice::Unknown };
            vec![notice; SUBSCRIPTION_CAPACITY + 10]
        })
    })
}

#[test]
fn a_subscription_whose_reader_falls_behind_ends_rather_than_queueing_without_limit() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let asked = start_hub_that_floods_a_subscription(&socket);
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();
    let subscription = client.follow(subscriptions::Subject::Hub).unwrap();

    let mut asked = std::iter::from_fn(|| asked.recv_timeout(Duration::from_secs(10)).ok());
    let Some(ClientRequest::Subscribe(started)) = asked.find(|request| matches!(request, ClientRequest::Subscribe(_)))
    else {
        panic!("it never subscribed")
    };
    let next = asked.next().expect("nothing was asked after subscribing");

    // Its ID, which it may have fallen behind on before the reply came, as here, where everything comes before it.
    let stopped = subscriptions::Subscribe { stop: vec![started.start[0].subscription_id], start: Vec::new() };
    assert_eq!(next, ClientRequest::Subscribe(stopped));
    assert_eq!(subscription.items.drain().count(), SUBSCRIPTION_CAPACITY);
    assert!(subscription.items.recv().is_err(), "it ended");
    assert_eq!(subscription.ended(), Some(Ended::FellBehind));
}

#[test]
fn a_hub_that_chose_another_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let newer = HelloReply {
        comment_ranges: false,
        client_7_companion: false,
        durable_retries_v1: false,
        streams: false,
        protocol_version: CLIENT_PROTOCOL_VERSION + 1,
        hub_version: "a".into(),
    };
    StandIn::greeting(ClientResponse::Hello(newer)).listen(&socket, |_| Does::Nothing);

    let connected = stand_in_hub::connect_at(&socket, "test");

    let error = connected.err().unwrap();
    assert!(error.is_version_mismatch(), "{error:?}");
    assert_eq!(error.older_side(), Some(OlderSide::Client { hub_version: "a".into() }));
}

#[test]
fn a_hub_that_goes_before_its_reply_to_stop_gets_out_has_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let asked = stand_in_hub::listen(&socket, |_| Does::HangsUp);

    stand_in_hub::connect_at(&socket, "test").unwrap().stop_hub().unwrap();

    let next = || asked.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(next(), ClientRequest::Hello(_)));
    assert!(matches!(next(), ClientRequest::HubShutdown));
}

struct Gone;

impl std::io::Write for Gone {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Shuts(std::net::TcpStream);

impl transport::Ends for Shuts {
    fn end(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }

    fn on_this_machine(&self) -> bool {
        true
    }
}

/// A write fails once the hub has gone, which the reader may not have found yet, as when the hub's machine went away
/// without a word, so the write ends the connection, as the reader would.
#[test]
fn a_write_that_fails_ends_the_connection() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    // Kept open, so the reader waits on it, and only the write can end the connection.
    let (_hub, _) = listener.accept().unwrap();
    let reader = stream.try_clone().unwrap();
    let transport = transport::Transport::new(reader, Gone, Shuts(stream));
    let client = Connection::over(transport).unwrap();

    let typed = client.terminal_typed(&"t".into(), Typed::Text { text: "x".into() });

    assert!(matches!(typed, Err(ClientError::Disconnected)), "{typed:?}");
    assert!(client.is_disconnected());
}

/// The device is the key the client dialed as, and the hello only says what it's called. A client that names no device,
/// or dialed by no key, is on none.
#[test]
fn a_connection_is_on_the_device_its_key_names() {
    let dir = tempfile::tempdir().unwrap();
    let [on, unnamed, keyless] = ["on", "unnamed", "keyless"].map(|name| dir.path().join(format!("{name}.sock")));
    let heard = stand_in_hub::listen(&on, |_| Does::Nothing);
    stand_in_hub::listen(&unnamed, |_| Does::Nothing);
    stand_in_hub::listen(&keyless, |_| Does::Nothing);

    let client = stand_in_hub::connect_as(&on, "the-key", Introduction::on("desktop", "Mac Studio")).unwrap();
    assert_eq!(client.device().map(protocol::model::DeviceId::as_str), Some("the-key"));
    let Ok(ClientRequest::Hello(hello)) = heard.recv() else { panic!("the hello wasn't heard first") };
    let said = protocol::model::ClientDevice { id: "the-key".into(), name: "Mac Studio".into() };
    assert_eq!(hello.device, Some(said));

    assert_eq!(stand_in_hub::connect_as(&unnamed, "the-key", "cli").unwrap().device(), None);
    let without_a_key = stand_in_hub::connect_at(&keyless, Introduction::on("desktop", "Mac Studio")).unwrap();
    assert_eq!(without_a_key.device(), None);
}

#[test]
fn a_start_answered_after_its_subscription_ended_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let (open, opened) = flume::bounded(1);
    let heard = stand_in_hub::listen(&socket, move |request| {
        let ClientRequest::Subscribe(subscribe) = request else { return Does::Nothing };
        let started = ClientResponse::Subscribed(subscriptions::Subscribed::default());
        let answered = Does::Answers(Box::new(ReplyOutcome::Response(started)));
        if subscribe.start.is_empty() { answered } else { Does::After(opened.clone(), Box::new(answered)) }
    });
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();
    let (subscription, _) = client.follow_all(Vec::new()).unwrap();
    let (changing, starting) = (subscription.changing(), client.clone());
    std::thread::spawn(move || changing.follow_only(&starting, vec![subscriptions::Subject::Hub]));
    let next = |what: &str, of: &dyn Fn(&subscriptions::Subscribe) -> bool| loop {
        let request = heard.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("never {what}"));
        if let ClientRequest::Subscribe(subscribe) = request
            && of(&subscribe)
        {
            return subscribe;
        }
    };
    let start = next("the start", &|subscribe| !subscribe.start.is_empty()).start[0].subscription_id;

    drop(subscription);
    next("the stop as it ended", &|subscribe| subscribe.stop == [start]);
    open.send(()).unwrap();

    next("the stop once the start was answered", &|subscribe| subscribe.stop == [start]);
}

#[test]
fn a_prepared_edit_reuses_its_id_and_never_goes_to_a_hub_without_durable_retries() {
    use protocol::client::comments::CommentEdit;
    use protocol::frame;

    let connect = |durable| {
        let (transport, server) = pipe();
        let channels = server.into_channels();
        let client = Connection::over(transport).unwrap();
        let answer = HubFrame::Reply {
            id: 1,
            outcome: ReplyOutcome::Response(ClientResponse::Hello(HelloReply {
                comment_ranges: false,
                protocol_version: CLIENT_PROTOCOL_VERSION,
                hub_version: "test".into(),
                streams: false,
                client_7_companion: false,
                durable_retries_v1: durable,
            })),
        };
        let hello = std::thread::scope(|scope| {
            scope.spawn(|| client.hello("test".into()).unwrap());
            let hello = channels.rx.recv_timeout(Duration::from_secs(10)).unwrap();
            channels.tx.send(frame::encode(&answer).unwrap()).unwrap();
            hello
        });
        let call = frame::read_call::<ClientRequest>(&hello).unwrap();
        let Ok(ClientRequest::Hello(offer)) = call.request else { panic!("expected hello") };
        assert!(offer.durable_retries_v1);
        (client, channels)
    };

    let (one, first) = connect(true);
    let edit = || CommentEdit { id: "comment".into(), text: "first edit".into() };
    let prepared = one.prepare(edit()).unwrap();
    let send = |id| {
        let error = protocol::client::ApiError::new(protocol::client::ErrorCode::Unavailable, "try again");
        let answer = HubFrame::Reply { id, outcome: ReplyOutcome::Error(error) };
        let line = std::thread::scope(|scope| {
            scope.spawn(|| assert!(matches!(one.call_prepared(&prepared), Err(ClientError::Api(_)))));
            let line = first.rx.recv_timeout(Duration::from_secs(10)).unwrap();
            first.tx.send(frame::encode(&answer).unwrap()).unwrap();
            line
        });
        let (call, key) = frame::read_invocation::<ClientRequest>(&line).unwrap();
        assert_eq!(call.request.unwrap(), ClientRequest::CommentEdit(edit()));
        key.unwrap()
    };
    let key = send(2);
    assert_eq!(send(3), key);
    let (unknown, next) = connect(true);
    assert!(unknown.call_prepared(&prepared).is_err());
    assert!(next.rx.try_recv().is_err());
    let (older, last) = connect(false);
    assert!(older.prepare(edit()).is_none());
    assert!(older.call_prepared(&prepared).is_err());
    assert!(last.rx.try_recv().is_err());
}

#[test]
fn a_hub_that_would_drop_the_range_receives_neither_the_draft_nor_the_comment() {
    use protocol::client::comments::CommentAdd;
    use protocol::client::drafts::WorkspaceCommentDraft;
    use protocol::model::{CommentDraft, CommentRange, DiffSide, LineSpan};

    let older = HelloReply {
        protocol_version: CLIENT_PROTOCOL_VERSION,
        hub_version: "older".into(),
        streams: false,
        client_7_companion: false,
        durable_retries_v1: false,
        comment_ranges: false,
    };
    let (client, heard) = StandIn::greeting(ClientResponse::Hello(older))
        .connect_pipe("test", |_| Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Ok))))
        .unwrap();
    let draft = CommentDraft {
        path: "src/main.rs".into(),
        side: DiffSide::New,
        line: 12,
        range: Some(CommentRange { old: None, new: Some(LineSpan { first: 8, last: 12 }), context: false }),
        text: "Why?".into(),
        editing: None,
    };
    let keep = WorkspaceCommentDraft { id: "w".into(), draft: Some(draft.clone()) };
    let save = CommentAdd {
        workspace_id: "w".into(),
        path: draft.path,
        side: draft.side,
        line: draft.line,
        range: draft.range,
        text: draft.text,
        client_request_id: None,
    };
    assert!(client.call(keep).is_err());
    assert!(client.call(save).is_err());
    assert!(heard.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
}
