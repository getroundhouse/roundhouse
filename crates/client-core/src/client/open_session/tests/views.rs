use std::sync::atomic::{AtomicU64, Ordering};

use protocol::client::listed::SessionRecords;
use protocol::client::reader::{Body, Document, ItemId};
use protocol::client::transcripts::{Outline, OutlineOutcome};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{Change, Delta, Filter, ReaderId, Snapshot, Window};
use protocol::client::{ClientRequest, session_records};
use protocol::event::NoticeLevel;
use protocol::model::{Place, Rev, Seq, SessionId};
use rrpc::{Delivery, Error, Incoming, Opening, Pending, Request, Result, Task};

use super::super::{OpenSession, View};
use super::{Idle, answered_simply, answers, follows_session, session};
use crate::client::queries::schedule;
use crate::stand_in_hub::StandIn;
use crate::{Connection, Hub};

struct Feed(flume::Receiver<Result<Delivery>>);
impl Incoming for Feed {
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
    approvals: flume::Sender<Seq>,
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
        if request.method.name == "Transcripts.approval" {
            let (id, seq): (SessionId, Seq) = rrpc::decode(&request.input)?;
            assert_eq!(id, session().id);
            self.approvals.send(seq).unwrap();
            if let Ok(error) = self.failures.try_recv() {
                return Err(error);
            }
            let asked = protocol::fixtures::approval_request("z", protocol::fixtures::to_run("ls"));
            let item = protocol::fixtures::item(
                seq,
                Body::ApprovalRequested {
                    approval_id: "z".into(),
                    request: Box::new(asked.request),
                    tool_use_id: None,
                    asked_by: None,
                },
            );
            return Ok(Pending::new(request.deadline.unwrap(), Box::pin(async move { rrpc::encode(Some(item)) })));
        }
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
            if request.method.name == "AgentCatalog.current" {
                return Err(Error::Unsupported);
            }
            assert!(request.watching);
            if request.method.name == "ChatRecords.current" {
                let (session_id,): (SessionId,) = rrpc::decode(&request.input)?;
                if session_id.as_str() == "deleted" {
                    return Err(Error::Expired);
                }
                let list = session_records::Snapshot::try_from(SessionRecords {
                    session_id,
                    rev: Rev::new(1),
                    subagents: vec![],
                    proposals: vec![],
                    open_questions: vec![],
                    replies_heard: vec![],
                    observations: vec![],
                })?;
                return Ok(Opening::Accepted {
                    initial: rrpc::encode(list)?,
                    through: 1,
                    next: Some(watch(&self.records)),
                });
            }
            if request.method.name == "Transcripts.outline" {
                let outline = Outline {
                    session: "s".into(),
                    through: Seq::FIRST,
                    prompts: vec![],
                    compactions: vec![],
                    next: None,
                };
                return Ok(Opening::Accepted {
                    initial: rrpc::encode(OutlineOutcome::Found(outline))?,
                    through: 1,
                    next: Some(watch(&self.outlines)),
                });
            }
            assert_eq!(request.method.name, "Transcripts.follow");
            assert!(request.watching);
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
    pub(super) approvals: flume::Receiver<Seq>,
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
    let (approvals, asked) = flume::unbounded();
    let (records, lists) = flume::unbounded();
    let (outlines, lines) = flume::unbounded();
    let (fail, failures) = flume::unbounded();
    let client =
        ClientToHub::client(Peer { id: AtomicU64::new(first), moves, follows, approvals, records, outlines, failures });
    connection.use_client_seven(client, schedule).unwrap();
    Server {
        connection,
        requests,
        approvals: asked,
        moves: commands,
        follows: streams,
        records: lists,
        outlines: lines,
        failures: fail,
    }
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
        };
        self.updates.send(Ok(Delivery::Value(rrpc::encode(delta).unwrap(), through))).unwrap();
    }
}

fn wait_for(open: &OpenSession, seq: u64, row: usize) {
    waiting::thread::wait("the item reached its display row", || {
        open.read(|log| log.row_of(Seq::new(seq)) == Some(row))
    });
}

#[test]
fn leaving_and_revisiting_the_same_anchor_rejects_the_first_visits_deliveries() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&session(), View::Own);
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
    assert!(
        !peer.requests.try_iter().any(|r| follows_session(&r).is_some() || matches!(r, ClientRequest::SessionRead(_)))
    );
}

#[test]
fn a_reopened_watch_moves_to_the_chosen_window_and_a_new_connection_starts_there() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&session(), View::Subagent("call".into()));
    let stream = peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    assert_eq!(stream.initial, Window::LATEST);
    assert_eq!(stream.document, open.document());
    assert_eq!(stream.document.child, Some("call".into()));
    let other = hub.open_transcript(&session(), View::Own);
    let end = peer.follows.recv_timeout(waiting::LIMIT).expect("a transcript watch");
    assert_eq!(end.document, other.document());
    assert_ne!(stream.reader, end.reader);

    open.move_window(around(6));
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (stream.reader, around(6), 1));
    stream.replace(around(6), 1, 6, 3, 10);
    wait_for(&open, 6, 2);
    let restored = Snapshot { through: Seq::new(10), ..snapshot(ReaderId(3)) };
    stream.updates.send(Ok(Delivery::Replace(rrpc::encode(restored).unwrap(), 10))).unwrap();
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (ReaderId(3), around(6), 1));
    stream.replace(Window::LATEST, 0, 10, 5, 10);
    stream.obsolete_progress(11);
    assert_eq!(open.version().through(), Seq::new(10));
    assert_eq!(open.version().window(), Some(around(6)));
    stream.replace(around(6), 1, 6, 2, 11);
    wait_for(&open, 6, 1);
    other.move_window(around(9));
    assert_eq!(peer.moves.recv_timeout(waiting::LIMIT).expect("a window move"), (end.reader, around(9), 1));
    drop(other);
    waiting::thread::wait("only the end reader closed", || end.updates.is_disconnected());
    assert!(!stream.updates.is_disconnected());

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
    waiting::thread::wait("the old watch closed", || stream.updates.is_disconnected());
    assert!(open.take_errors().is_empty());
}
