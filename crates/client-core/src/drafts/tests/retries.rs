use std::io;

use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, HelloReply, HubFrame, Outcome, ReplyOutcome,
};
use protocol::frame::{self, Invocation};
use protocol::rpc::Route;

use super::*;
use crate::{ClientError, Ends, Streams, Transport};

struct Link {
    _open: crate::Open,
    close: crate::PipeClose,
    calls: flume::Sender<Attempt>,
}

struct Attempt {
    bytes: Vec<u8>,
    reply: flume::Sender<crate::Result<Vec<u8>>>,
}

impl Ends for Link {
    fn end(&self) {
        self.close.close();
    }

    fn on_this_machine(&self) -> bool {
        true
    }

    fn hub_key(&self) -> Option<String> {
        Some("the same hub".into())
    }

    fn streams(&self) -> Option<&dyn Streams> {
        Some(self)
    }
}

impl Streams for Link {
    fn follow(&self, _: Box<dyn Fn(HubFrame) -> bool + Send + Sync>) -> io::Result<()> {
        Ok(())
    }

    fn call(&self, request: &[u8], _: Route, _: Option<&mut crate::diagnostics::Progress>) -> crate::Result<Vec<u8>> {
        let (reply, answer) = flume::bounded(1);
        self.calls.send(Attempt { bytes: request.to_vec(), reply }).unwrap();
        answer.recv_timeout(waiting::LIMIT).unwrap()
    }
}

fn connect(durable: bool) -> (Connection, flume::Receiver<Attempt>) {
    let (client, server) = crate::pipe();
    let (reader, writer, open) = client.into_parts();
    let control = server.into_channels();
    let (calls, heard) = flume::unbounded();
    let link = Link { _open: open, close: control.closer.clone(), calls };
    let client = Connection::over(Transport::new(reader, writer, link)).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| client.hello("test".into()).unwrap());
        let offer = control.rx.recv_timeout(waiting::LIMIT).unwrap();
        let hello = frame::read_call::<ClientRequest>(&offer).unwrap();
        let answer = HelloReply {
            comment_ranges: false,
            protocol_version: CLIENT_PROTOCOL_VERSION,
            hub_version: "test".into(),
            streams: true,
            client_7_companion: false,
            durable_retries_v1: durable,
        };
        let outcome = ReplyOutcome::Response(ClientResponse::Hello(answer));
        control.tx.send(frame::encode(&HubFrame::Reply { id: hello.id, outcome }).unwrap()).unwrap();
    });
    (client, heard)
}

fn change(text: &str) -> DraftChange {
    DraftChange::NewWorkspace(NewWorkspaceDraftToKeep { text: text.into(), ..NewWorkspaceDraftToKeep::default() })
}

impl Attempt {
    fn id(&self) -> protocol::model::RpcId {
        let call = frame::decode::<Invocation<ClientRequest>>(&self.bytes).unwrap();
        assert!(matches!(call.request, ClientRequest::NewWorkspaceDraftKeep(_)));
        call.operation_id.unwrap()
    }

    fn reset(&self) {
        self.reply.send(Err(ClientError::Io(io::ErrorKind::ConnectionReset.into()))).unwrap();
    }

    fn kept(&self, text: &str) -> KeptDraft {
        let kept = NewWorkspaceDraft { text: text.into(), rev: Rev::new(3), ..NewWorkspaceDraft::default() };
        self.reply.send(Ok(frame::encode(&Outcome::Response(&kept)).unwrap())).unwrap();
        KeptDraft::new_workspace(&kept)
    }
}

#[test]
fn a_save_that_disconnects_is_sent_again_unchanged_on_the_next_connection() {
    let (one, first) = connect(true);
    let drafts = Drafts::start(&one);
    drafts.set(change("first"));
    let sent = first.recv_timeout(waiting::LIMIT).unwrap();
    let id = sent.id();
    sent.reply.send(Err(rrpc::Error::Disconnected.into())).unwrap();
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert!(drafts.unkept(&DraftKey::NewWorkspace));

    let (two, next) = connect(true);
    drafts.reconnect(&two);
    let retry = next.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(sent.bytes, retry.bytes);
    let latest = retry.kept("a later edit elsewhere");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.unkept(&DraftKey::NewWorkspace));

    let older = NewWorkspaceDraft { text: "old".into(), rev: Rev::new(2), ..NewWorkspaceDraft::default() };
    assert!(!drafts.from_elsewhere(&KeptDraft::new_workspace(&older)));
    assert!(drafts.from_elsewhere(&latest), "the client should take the later text");
    drafts.took(latest);
    drafts.set(change("another edit"));
    let fresh = next.recv_timeout(waiting::LIMIT).unwrap();
    assert_ne!(id, fresh.id());
    fresh.kept("another edit");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
}

#[test]
fn a_reset_stream_retries_the_same_edit_without_a_reconnect() {
    let (client, heard) = connect(true);
    let lasting = crate::client::Lasting::default();
    client.share(&lasting);
    let stats = lasting.recorder.watch();
    let drafts = Drafts::start(&client);
    drafts.set(change("one"));
    let sent = heard.recv_timeout(waiting::LIMIT).unwrap();
    sent.reset();
    let retry = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(sent.id(), retry.id());
    assert_eq!(sent.bytes, retry.bytes);
    let same = retry.kept("one");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.from_elsewhere(&same));
    assert_eq!(stats.completed().iter().map(|c| c.retry).collect::<Vec<_>>(), [false, true]);
    assert!(!drafts.unkept(&DraftKey::NewWorkspace));
}

#[test]
fn a_new_edit_replaces_a_pending_retry_and_gets_its_own_id() {
    let (client, heard) = connect(true);
    let drafts = Drafts::start(&client);
    drafts.set(change("first"));
    let first = heard.recv_timeout(waiting::LIMIT).unwrap();
    drafts.set(change("second"));
    first.reset();

    let second = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_ne!(first.id(), second.id());
    let call = frame::decode::<Invocation<ClientRequest>>(&second.bytes).unwrap();
    let ClientRequest::NewWorkspaceDraftKeep(request) = call.request else { panic!("expected a draft") };
    assert_eq!(request.draft.text, "second");
    second.kept("second");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.unkept(&DraftKey::NewWorkspace));
}

#[test]
fn reconnecting_to_an_older_hub_never_turns_a_prepared_save_into_a_fresh_write() {
    let (one, first) = connect(true);
    let drafts = Drafts::start(&one);
    drafts.set(change("first"));
    let sent = first.recv_timeout(waiting::LIMIT).unwrap();
    sent.reply.send(Err(rrpc::Error::Disconnected.into())).unwrap();

    let (older, bare) = connect(false);
    drafts.reconnect(&older);
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert!(bare.is_empty());
    assert!(drafts.unkept(&DraftKey::NewWorkspace));

    let (again, heard) = connect(true);
    drafts.reconnect(&again);
    let retry = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(sent.id(), retry.id());
    retry.kept("first");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
}

#[test]
fn older_hubs_still_get_bare_saves_on_reconnect() {
    let (one, first) = connect(false);
    let drafts = Drafts::start(&one);
    drafts.set(change("first"));
    let sent = first.recv_timeout(waiting::LIMIT).unwrap();
    let request = frame::decode::<ClientRequest>(&sent.bytes).unwrap();
    assert!(matches!(request, ClientRequest::NewWorkspaceDraftKeep(_)));
    sent.reply.send(Err(rrpc::Error::Disconnected.into())).unwrap();

    let (two, next) = connect(false);
    drafts.reconnect(&two);
    let retry = next.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(sent.bytes, retry.bytes);
    retry.kept("first");
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
}

#[test]
fn a_file_stream_retries_even_with_no_draft_waiting() {
    let (client, heard) = connect(true);
    let drafts = Drafts::start(&client);
    let upload = file("notes");
    let attachment = upload.attachment.clone();
    drafts.attach(FilesFor::NewWorkspace, upload);
    let sent = heard.recv_timeout(waiting::LIMIT).unwrap();
    sent.reset();
    let retry = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(retry.bytes, sent.bytes);
    retry.reply.send(Ok(frame::encode(&Outcome::Response(&attachment)).unwrap())).unwrap();
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();

    drafts.detach(FilesFor::NewWorkspace, &attachment.id);
    let removed = heard.recv_timeout(waiting::LIMIT).unwrap();
    removed.reset();
    let retry = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(removed.bytes, retry.bytes);
    retry.reply.send(Ok(frame::encode(&Outcome::Response(())).unwrap())).unwrap();
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
}

#[test]
fn an_unanswered_composer_edit_retries_on_the_same_device_with_the_same_id_and_typed_time() {
    use protocol::client::chats::ChatRefusal;
    use protocol::client::v7::ClientToHub;

    use crate::client::queries::{Peer, control_pipe, schedule};

    let dial = |device| {
        let (connection, _) = control_pipe(device);
        let (send, heard) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), schedule).unwrap();
        (connection, heard)
    };
    let (first, heard) = dial("mac");
    let drafts = Drafts::start(&first);
    drafts.set(DraftChange::Composer(chat("a"), DraftToKeep::new("original")));
    let sent = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(sent.request.method.name, "ChatDrafts.save_composer");
    sent.respond.send(Err(rrpc::Error::Disconnected)).unwrap();

    let (other, refused) = dial("phone");
    drafts.reconnect(&other);
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert!(refused.is_empty());
    assert!(drafts.unkept(&DraftKey::Composer(chat("a"))));

    let (same, heard) = dial("mac");
    drafts.reconnect(&same);
    let retry = heard.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(retry.request.input, sent.request.input);
    let later = told("a", 5, "later edit");
    retry.answers(Ok::<_, ChatRefusal>(later.clone()));
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&told("a", 4, "old"))));
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&later)));
}
