use std::sync::atomic::{AtomicU64, Ordering};

use protocol::client::reader::{Body, Document, ItemId};
use protocol::client::transcripts::{Outline, OutlineCursor, OutlineOutcome};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{Change, Delta, Filter, ReaderId, Snapshot, Window};
use protocol::client::{ClientRequest, related_records};
use protocol::event::NoticeLevel;
use protocol::model::{ChatId, Place, Rev, Seq};
use rrpc::{Delivery, Error, Incoming, Opening, Pending, Request, Result, Task};

use super::super::{TranscriptReader, View};
use super::{Idle, answered_simply, answers};
use crate::client::queries::schedule;
use crate::stand_in_hub::StandIn;
use crate::{Connection, Hub};

struct Feed(flume::Receiver<Result<Delivery>>);
impl Incoming for Feed {
    fn generation(&self) -> Result<std::sync::Arc<dyn rrpc::Generation>> {
        Ok(std::sync::Arc::new(crate::client::list_watch_tests::Current))
    }

    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async { self.0.recv_async().await.map_err(|_| Error::Disconnected)? })
    }
}

type Updates = flume::Sender<Result<Delivery>>;
type Moved = (ReaderId, Window, u64);
pub(super) struct Stream {
    reader: ReaderId,
    document: Document,
    pub(super) initial: Window,
    pub(super) updates: Updates,
}

struct Peer {
    id: AtomicU64,
    follows: flume::Sender<Stream>,
    moves: flume::Sender<Moved>,
    records: flume::Sender<Updates>,
    outlines: flume::Sender<Updates>,
    failures: flume::Receiver<Error>,
}

fn watch(send: &flume::Sender<Updates>) -> Box<dyn Incoming> {
    let (updates, rx) = flume::unbounded();
    if send.send(updates).is_err() {
        return Box::new(Idle);
    }
    Box::new(Feed(rx))
}

fn snapshot(reader: ReaderId) -> Snapshot {
    Snapshot { reader, through: Seq::FIRST, writing: None }
}

impl rrpc::Link for Peer {
    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Transcripts.move_window");
        let moved: Moved = rrpc::decode(&request.input)?;
        self.moves.send(moved).unwrap();
        if let Ok(error) = self.failures.try_recv() {
            return Ok(Pending::new(request.deadline.unwrap(), Box::pin(async move { Err(error) })));
        }
        // A delayed receipt must not hold up the next move, cancellation or the subscription itself.
        let result: Task<'static, Vec<u8>> =
            if moved.2 == 1 { Box::pin(std::future::pending()) } else { Box::pin(async { rrpc::encode(()) }) };
        Ok(Pending::new(request.deadline.unwrap(), result))
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(async move {
            assert!(request.watching);
            // What a connection waits for before it's ready, as an older hub answers.
            if !request.method.name.starts_with("Transcripts.") {
                return Err(Error::Unsupported);
            }
            if request.method.name == "Transcripts.related" {
                let (chat_id,): (ChatId,) = rrpc::decode(&request.input)?;
                if chat_id.as_str() == "deleted" {
                    return Err(Error::Expired);
                }
                let list = related_records::Snapshot {
                    starts: Vec::new(),
                    chat_id,
                    rev: Rev::new(1),
                    subagents: vec![],
                    proposals: vec![],
                    open_questions: vec![],
                    replies_heard: vec![],
                    observations: vec![],
                };
                return Ok(Opening::Accepted {
                    initial: rrpc::encode(list)?,
                    through: 1,
                    next: Some(watch(&self.records)),
                });
            }
            if request.method.name == "Transcripts.outline" {
                let (chat, _): (ChatId, Option<OutlineCursor>) = rrpc::decode(&request.input)?;
                let outline = Outline { chat, through: Seq::FIRST, prompts: vec![], compactions: vec![], next: None };
                return Ok(Opening::Accepted {
                    initial: rrpc::encode(OutlineOutcome::Found(outline))?,
                    through: 1,
                    next: Some(watch(&self.outlines)),
                });
            }
            assert_eq!(request.method.name, "Transcripts.follow");
            let (document, window): (Document, Window) = rrpc::decode(&request.input)?;
            if document.chat.as_str() == "deleted" {
                return Err(Error::Expired);
            }
            let reader = ReaderId(self.id.fetch_add(1, Ordering::Relaxed));
            let (updates, rx) = flume::unbounded();
            self.follows.send(Stream { reader, document, initial: window, updates }).unwrap();
            Ok(Opening::Accepted {
                initial: rrpc::encode(snapshot(reader))?,
                through: 1,
                next: Some(Box::new(Feed(rx))),
            })
        })
    }
}

pub(super) struct Server {
    pub(super) connection: Connection,
    requests: flume::Receiver<ClientRequest>,
    moves: flume::Receiver<Moved>,
    pub(super) follows: flume::Receiver<Stream>,
    pub(super) records: flume::Receiver<Updates>,
    pub(super) outlines: flume::Receiver<Updates>,
    pub(super) failures: flume::Sender<Error>,
}

pub(super) fn server(first: u64) -> Server {
    let (connection, requests) =
        StandIn::default().dialed_as("phone").connect_pipe("test", |r| answers(answered_simply(&r))).unwrap();
    attach(connection, requests, first)
}

impl Connection {
    pub(crate) fn listen_for_reader(&self) -> impl Fn() -> bool + use<> {
        let peer = attach(self.clone(), flume::unbounded().1, 1);
        move || !peer.follows.is_empty()
    }
}

fn attach(connection: Connection, requests: flume::Receiver<ClientRequest>, first: u64) -> Server {
    let (moves, commands) = flume::unbounded();
    let (follows, streams) = flume::unbounded();
    let (records, lists) = flume::unbounded();
    let (outlines, lines) = flume::unbounded();
    let (fail, failures) = flume::unbounded();
    let client = ClientToHub::client(Peer { id: AtomicU64::new(first), moves, follows, records, outlines, failures });
    connection.use_client_seven(client, schedule).unwrap();
    Server { connection, requests, moves: commands, follows: streams, records: lists, outlines: lines, failures: fail }
}

pub(super) fn around(seq: u64) -> Window {
    Window::Around { filter: Filter::Conversation, item: ItemId { seq: Seq::new(seq), member: 2 }, before: 3, after: 1 }
}

impl Stream {
    fn obsolete_progress(&self, through: u64) {
        // One delivery can be in progress, one queued and one on its way to the
        // queue. Once the peer has handed off four, the first has been processed.
        for _ in 0..4 {
            self.updates.send(Ok(Delivery::Progress(through))).unwrap();
        }
        waiting::thread::wait("the reader consumed the old window's progress", || self.updates.is_empty());
    }

    pub(super) fn replace(&self, window: Window, generation: u64, seq: u64, place: u64, through: u64) {
        let mut item = protocol::fixtures::item(
            Seq::new(seq),
            Body::Notice { level: NoticeLevel::Info, message: format!("{seq}") },
        );
        item.order.position = Place::new(place);
        item.place = item.order.position;
        let change = Change::Replace { newest: vec![item], writing: None, complete: true, groups: Vec::new() };
        let delta = Delta {
            through: Seq::new(through),
            window,
            change,
            generation,
            last: Place::new(place),
            earlier: place > 1,
            later: false,
            waiting: Some(protocol::client::window::Waiting::default()),
        };
        self.updates.send(Ok(Delivery::Value(rrpc::encode(delta).unwrap(), through))).unwrap();
    }
}

fn wait_for(open: &TranscriptReader, seq: u64, row: usize) {
    waiting::thread::wait("the item reached its display row", || {
        open.read(|log| log.row_of(Seq::new(seq)) == Some(row))
    });
}

#[test]
fn leaving_and_revisiting_the_same_anchor_rejects_the_first_visits_deliveries() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&"s".into(), View::Own);
    let stream = peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    let moved = || peer.moves.recv_timeout(waiting::LIMIT).expect("a window move");
    stream.replace(Window::LATEST, 0, 20, 10, 20);
    wait_for(&open, 20, 9);
    let first = open.version();
    let at = Window::At { filter: Filter::Conversation, position: Place::FIRST, before: 0, after: 8 };
    for (generation, window) in [(1, around(6)), (2, at), (3, around(6))] {
        open.move_window(window);
        open.move_window(window);
        assert_eq!(moved(), (stream.reader, window, generation));
    }
    stream.replace(around(6), 1, 6, 3, 20);
    stream.replace(at, 2, 1, 1, 20);
    stream.obsolete_progress(21);
    assert_eq!(open.version().through(), Seq::new(20));
    assert_eq!(open.version().window(), Some(Window::LATEST));
    stream.replace(around(6), 3, 6, 3, 21);
    stream.replace(around(6), 3, 6, 3, 21);
    stream.updates.send(Ok(Delivery::Progress(22))).unwrap();
    waiting::thread::wait("the duplicate arrived", || open.read(|l| l.through() == Seq::new(22)));
    assert_eq!(open.version().items().len(), 1);
    assert_eq!(open.version().row_of(Seq::new(6)), Some(2));
    assert_eq!(first.row_count(), 10);
    assert!(open.take_errors().is_empty());

    drop(open);
    waiting::thread::wait("the watch closed", || stream.updates.is_disconnected());
    assert!(peer.requests.try_iter().all(|r| matches!(r, ClientRequest::Hello(_) | ClientRequest::Subscribe(_))));
}

#[test]
fn a_reopened_watch_moves_to_the_chosen_window_and_a_new_connection_starts_there() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&"s".into(), View::Subagent("call".into()));
    let stream = peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    assert_eq!(stream.initial, Window::LATEST);
    assert_eq!(stream.document, open.document());
    assert_eq!(stream.document.child, Some("call".into()));
    let other = hub.open_transcript(&"s".into(), View::Own);
    let end = peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    assert_eq!(end.document, other.document());
    assert_ne!(stream.reader, end.reader);

    let related = peer.records.recv_timeout(waiting::LIMIT).unwrap();
    end.replace(Window::LATEST, 0, 1, 1, 1);
    waiting::thread::wait("main caught up", || other.caught_up());
    move_child(&peer, &open, &stream);
    other.move_window(around(9));
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (end.reader, around(9), 1));
    drop(other);
    waiting::thread::wait("only the end reader closed", || end.updates.is_disconnected());
    assert!(!stream.updates.is_disconnected());
    assert!(!related.is_disconnected());
    assert!(peer.records.is_empty());

    let kept = hub.records().unwrap();
    let held = || kept.snapshot().subagents(&"s".into()).first().map(|record| record.rev.get());
    publish(&related, 99);
    waiting::thread::wait("establish high revision", || held() == Some(99));
    let replacement = server(4);
    hub.carry_on_to(&replacement.connection);
    let next = replacement.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    assert_eq!(next.initial, around(6));
    waiting::thread::wait("the new snapshot", || open.read(|log| log.through() == Seq::FIRST));
    assert!(!open.version().complete(), "the previous rows do not complete a new watch");
    assert_eq!(open.version().row_of(Seq::new(6)), Some(1));
    next.replace(next.initial, 0, 1, 1, 1);
    wait_for(&open, 1, 0);
    assert_eq!(open.version().row_count(), 1);
    assert_eq!(open.version().row_of(Seq::new(6)), None);
    assert!(replacement.moves.is_empty());
    let resumed = replacement.records.recv_timeout(waiting::LIMIT).unwrap();
    waiting::thread::wait("old records released", || related.is_disconnected());
    waiting::thread::wait("the old watch closed", || stream.updates.is_disconnected());
    assert!(open.take_errors().is_empty());

    waiting::thread::wait("restored empty baseline rev 1", || held().is_none());
    waiting::thread::wait("reconnected visible", || open.caught_up());
    assert!(
        !resumed.is_disconnected(),
        "first replacement watch dropped with {} more queued",
        replacement.records.len()
    );
    assert!(replacement.records.is_empty(), "unexpected duplicate subscription");
    publish(&resumed, 2);
    waiting::thread::wait("restored delta rev 2", || held() == Some(2));
    drop(open);
    waiting::thread::wait("last reader released", || resumed.is_disconnected());

    waiting::thread::wait("released records", || held().is_none());
}

fn move_child(peer: &Server, open: &TranscriptReader, stream: &Stream) {
    open.move_window(around(6));
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (stream.reader, around(6), 1));
    stream.replace(around(6), 1, 6, 3, 10);
    wait_for(open, 6, 2);
    waiting::thread::wait("child caught up", || open.caught_up());
    assert!(peer.records.is_empty(), "both readers share the related records");
    assert_eq!(peer.outlines.len(), 1, "only the main reader follows the outline");
    let restored = Snapshot { through: Seq::new(10), ..snapshot(ReaderId(3)) };
    stream.updates.send(Ok(Delivery::Replace(rrpc::encode(restored).unwrap(), 10))).unwrap();
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (ReaderId(3), around(6), 1));
    stream.replace(Window::LATEST, 0, 10, 5, 10);
    stream.obsolete_progress(11);
    assert_eq!(open.version().through(), Seq::new(10));
    assert_eq!(open.version().window(), Some(around(6)));
    stream.replace(around(6), 1, 6, 2, 11);
    wait_for(open, 6, 1);
}

fn publish(updates: &Updates, revision: u64) {
    let mut sub = protocol::fixtures::subagent("call");
    sub.rev = Rev::new(revision);
    let changed = related_records::Update::Changed(related_records::Change::Subagent(sub));
    updates.send(Ok(Delivery::Value(rrpc::encode(changed).unwrap(), revision))).unwrap();
}

#[test]
fn revocation_after_delivery_forgets_related_records_even_while_the_window_is_open() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let reader = hub.open_transcript(&"s".into(), View::Own);
    let stream = peer.follows.recv_timeout(waiting::LIMIT).unwrap();
    let related = peer.records.recv_timeout(waiting::LIMIT).unwrap();
    stream.replace(Window::LATEST, 0, 1, 1, 1);
    let kept = hub.records().unwrap();
    let empty = || kept.snapshot().subagents(&"s".into()).is_empty();
    publish(&related, 2);
    waiting::thread::wait("received the subagent", || reader.caught_up() && !empty());
    related.send(Err(Error::Unauthorized)).unwrap();
    waiting::thread::wait("released access", || empty() && stream.updates.is_disconnected());
    assert!(!reader.caught_up());
    waiting::thread::wait("reported the revocation", || !reader.take_errors().is_empty());
}

#[test]
fn keeping_a_hundred_places_releases_their_reads_and_reopens_only_the_selected_window() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let mut places = Vec::new();
    for visit in 0..100 {
        let open = hub.open_transcript(&format!("chat-{visit}").into(), View::Own);
        let stream = peer.follows.recv_timeout(waiting::LIMIT).unwrap();
        let related = peer.records.recv_timeout(waiting::LIMIT).unwrap();
        let outline = peer.outlines.recv_timeout(waiting::LIMIT).unwrap();
        open.move_window(around(6));
        assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).unwrap().1, around(6));
        stream.replace(around(6), 1, 6, 3, 10);
        waiting::thread::wait("window and metadata arrived", || open.caught_up());
        places.push(open.bookmark());
        drop(open);
        waiting::thread::wait("no readers between visits", || {
            stream.updates.is_disconnected() && related.is_disconnected() && outline.is_disconnected()
        });
    }

    let next = server(200);
    hub.carry_on_to(&next.connection);
    let resumed = places[4].resume();
    let stream = next.follows.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(stream.document.chat.as_str(), "chat-4");
    assert_eq!(stream.initial, around(6));
    assert_eq!(resumed.version().row_of(Seq::new(6)), Some(2));
    stream.replace(around(6), 0, 12, 4, 12);
    waiting::thread::wait("the reply while away is visible", || resumed.caught_up());
    assert_eq!(resumed.version().row_of(Seq::new(12)), Some(3));
    assert_eq!(next.records.len(), 1);
    assert_eq!(next.outlines.len(), 1);
    assert!(next.follows.is_empty() && next.moves.is_empty());
}
