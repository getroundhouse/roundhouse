use std::sync::Arc;
use std::time::Duration;

use rrpc::{Context, Domain, Error, HandlerResult, Link, OperationId, Reply, Task, encode};
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, advance};

use crate::frame::{Frame, Start};
use crate::tests::{Peer, channel};
use crate::{Limits, Pipe, Server, Session, Transport};

struct Screen;
impl Domain for Screen {
    type Key = u64;

    const NAME: &'static str = "screen";
}

#[rrpc::service]
trait Draw {
    #[rpc(timeout = Duration::from_secs(5), retry = never, ordering = Screen(id))]
    fn draw(id: u64) -> Command<()>;

    #[rpc(timeout = Duration::from_secs(5), retry = deduplicated, key = sequence, ordering = Screen(id))]
    fn clear(id: u64, sequence: u64) -> Command<u64>;
}

#[rrpc::protocol]
trait Paint: Draw {}

struct Canvas(mpsc::Sender<u64>, Arc<Notify>);

impl Draw for Canvas {
    async fn draw(&self, cx: Context, id: u64) -> HandlerResult<()> {
        self.0.send(id).await.unwrap();
        self.1.notified().await;
        cx.reply(())
    }

    async fn clear(&self, cx: Context, id: u64, _: u64) -> HandlerResult<u64> {
        self.0.send(id).await.unwrap();
        cx.reply(id)
    }
}

fn setup() -> (Session, DrawClient, mpsc::Receiver<u64>, Arc<Notify>) {
    let (transport, mut peer) = channel();
    let (tx, rx) = mpsc::channel(5);
    let gate = Arc::new(Notify::new());
    let server = Server::new(Paint::server(Canvas(tx, gate.clone())), Limits::default());
    tokio::spawn(async move {
        while let Some(pipe) = peer.recv().await {
            let server = server.clone();
            tokio::spawn(async move {
                let _ = server.serve(pipe).await;
            });
        }
    });
    let session = Session::new(transport, Limits::default());
    (session.clone(), DrawClient::new(Paint::client(session)), rx, gate)
}

#[tokio::test(start_paused = true)]
async fn a_key_orders_different_methods_without_blocking_another_key() {
    let (_session, c, mut seen, gate) = setup();
    let first = tokio::spawn({
        let c = c.clone();
        async move { c.draw(9).await }
    });
    assert_eq!(seen.recv().await, Some(9));
    let second = tokio::spawn({
        let c = c.clone();
        async move { c.clear(9, 1).await }
    });
    assert_eq!(c.clear(8, 2).await.unwrap(), 8);
    assert_eq!(seen.recv().await, Some(8));
    assert!(seen.try_recv().is_err());
    gate.notify_one();
    assert!(first.await.unwrap().is_ok());
    assert_eq!(second.await.unwrap().unwrap(), 9);
    assert_eq!(seen.recv().await, Some(9));
}

#[tokio::test(start_paused = true)]
async fn a_key_cannot_be_substituted_in_a_prepared_call_or_on_the_wire() {
    let (session, c, mut seen, _gate) = setup();
    let p = c.prepare_clear(5, 15).unwrap();
    let id: OperationId = p.id().clone();
    assert!(matches!(c.prepare_clear_with(id.clone(), 5, 16), Err(Error::Conflict)));
    let mut request =
        Paint::client(session.clone()).request("Draw.clear", encode((5u64, 16u64)).unwrap(), None).unwrap();
    request.id = Some(id);
    assert!(matches!(session.exchange(request).await, Err(Error::Conflict)));
    assert!(seen.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_lost_reply_keeps_both_ordered_calls_off_the_replacement() {
    let (transport, mut peer) = channel();
    let session = Session::new(transport, Limits::default());
    let c = DrawClient::new(Paint::client(session.clone()));
    let (replacement, mut next_peer) = channel();
    let (tx, mut seen) = mpsc::channel(2);
    let gate = Arc::new(Notify::new());
    let server = || Server::new(Paint::server(Canvas(tx.clone(), gate.clone())), Limits::default());
    gate.notify_one();

    let first = c.draw(9).enqueue().unwrap();
    let second = c.clear(9, 1).enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let lost = pipe.send.replace(Box::new(tokio::io::sink())).unwrap();
    let old = server();
    let serving = tokio::spawn(async move { old.serve(pipe).await });
    // Both handlers may already have acted when the transport loses the replies.
    assert_eq!(seen.recv().await, Some(9));
    assert_eq!(seen.recv().await, Some(9));
    session.replace(replacement).unwrap();
    drop(lost);
    assert_eq!(first.await, Err(Error::Disconnected));
    assert_eq!(second.await, Err(Error::Disconnected));
    assert!(peer.is_empty() && next_peer.is_empty());
    serving.await.unwrap().unwrap();

    let next = c.clear(9, 2).enqueue().unwrap();
    let pipe = next_peer.recv().await.unwrap();
    let fresh = server();
    let serving = tokio::spawn(async move { fresh.serve(pipe).await });
    assert_eq!(next.await, Ok(9));
    assert_eq!(seen.try_recv().unwrap(), 9);
    assert!(next_peer.is_empty() && seen.is_empty());
    serving.await.unwrap().unwrap();
}

struct Delayed(Arc<Notify>, Peer);

impl Transport for Delayed {
    fn peer(&self) -> Vec<u8> {
        self.1.peer()
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            self.0.notified().await;
            self.1.open().await
        })
    }
}

#[tokio::test(start_paused = true)]
async fn expiry_before_the_write_skips_only_that_request_and_leaves_no_wire_gap() {
    let (transport, mut peer) = channel();
    let open = Arc::new(Notify::new());
    let session = Session::new(Delayed(open.clone(), transport), Limits::default());
    let c = DrawClient::new(Paint::client(session));
    let short = Instant::now() + Duration::from_secs(1);
    let first = c.clear(9, 1).enqueue().unwrap();
    let expired = c.clear(9, 2).until(short.into()).enqueue().unwrap();
    let last = c.clear(9, 3).enqueue().unwrap();
    advance(Duration::from_secs(1)).await;
    assert_eq!(expired.await, Err(Error::Timeout));
    assert!(peer.is_empty());

    open.notify_one();
    let mut pipe = peer.recv().await.unwrap();
    for (ticket, sequence) in [(0, 1), (1, 3)] {
        let (number, start) = pipe.read::<(u64, Start)>(4096).await.unwrap();
        assert_eq!(number, ticket);
        assert_eq!(rrpc::decode::<(u64, u64)>(&start.input).unwrap(), (9, sequence));
        assert_eq!(start.remaining, Duration::from_secs(4));
        pipe.write((ticket, Frame::Reply(encode(Reply::new(sequence)).unwrap())), 4096).await.unwrap();
    }
    assert_eq!(last.await, Ok(3));
    assert_eq!(first.await, Ok(1));
}

#[tokio::test(start_paused = true)]
async fn an_in_flight_timeout_fences_the_key_and_replacement_discards_unsent_input() {
    let (transport, mut peer) = channel();
    let session = Session::new(transport, Limits { calls: 2, ..Limits::default() });
    let c = DrawClient::new(Paint::client(session.clone()));
    let lost = c.draw(9).enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let _: (u64, Start) = pipe.read(4096).await.unwrap();
    advance(Duration::from_secs(5)).await;
    assert_eq!(lost.await, Err(Error::Timeout));
    assert!(matches!(c.draw(9).enqueue(), Err(Error::Disconnected)));
    assert!(peer.is_empty());

    let (waiting, pending) = channel();
    session.replace(Delayed(Arc::default(), waiting)).unwrap();
    let unsent = c.draw(9).enqueue().unwrap();
    let (next, mut fresh) = channel();
    session.replace(next).unwrap();
    assert_eq!(unsent.await, Err(Error::Disconnected));
    let call = c.clear(9, 3).enqueue().unwrap();
    let mut stream = fresh.recv().await.unwrap();
    let (number, sent) = stream.read::<(u64, Start)>(4096).await.unwrap();
    assert_eq!((number, sent.name.as_str()), (0, "Draw.clear"));
    stream.write((number, Frame::Reply(encode(Reply::new(9_u64)).unwrap())), 4096).await.unwrap();
    assert_eq!(call.await, Ok(9));
    assert!(fresh.is_empty() && pending.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_previous_reader_waiting_for_eof_neither_reserves_the_last_slot_nor_holds_the_key() {
    let limits = Limits { calls: 1, ..Limits::default() };
    let (transport, mut peer) = channel();
    let c = DrawClient::new(Paint::client(Session::new(transport, limits)));
    let (tx, mut seen) = mpsc::channel(2);
    let server = Server::new(Paint::server(Canvas(tx, Arc::default())), limits);
    let first = c.clear(9, 1).enqueue().unwrap();
    let mut old = peer.recv().await.unwrap();
    let request: (u64, Start) = old.read(4096).await.unwrap();
    let (client, worker) = tokio::io::duplex(4096);
    old.recv = Box::new(worker);
    let mut held = Pipe::new(client, tokio::io::empty());
    held.write(request, 4096).await.unwrap();
    let original = server.clone();
    let opened = tokio::spawn(async move { original.serve(old).await });
    assert_eq!(first.await, Ok(9));
    assert!(!opened.is_finished());

    let next = c.clear(9, 2).enqueue().unwrap();
    let pipe = peer.recv().await.unwrap();
    let serving = tokio::spawn(async move { server.serve(pipe).await });
    assert_eq!(next.await, Ok(9));
    assert_eq!(seen.try_recv().unwrap(), 9);
    assert_eq!(seen.try_recv().unwrap(), 9);
    drop(held);
    opened.await.unwrap().unwrap();
    serving.await.unwrap().unwrap();
}

#[test]
fn a_dedicated_producer_can_submit_in_order_and_wait_off_the_executor() {
    assert!(tokio::runtime::Handle::try_current().is_err());
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let (transport, mut peer) = channel();
    let (tx, mut seen) = mpsc::channel(2);
    let server = Server::new(Paint::server(Canvas(tx, Arc::default())), Limits::default());
    let session = Session::with_executor(transport, Limits::default(), runtime.handle().clone());
    let c = DrawClient::new(Paint::client(session));

    let first = c.clear(9, 1).enqueue().unwrap();
    let second = c.clear(9, 2).with_reply().enqueue().unwrap();
    let serving = runtime.spawn(async move { server.serve(peer.recv().await.unwrap()).await });
    assert_eq!(second.wait(), Ok(Reply::new(9)));
    assert_eq!(first.wait(), Ok(9));
    runtime.block_on(serving).unwrap().unwrap();
    assert_eq!(seen.try_recv().unwrap(), 9);
    assert_eq!(seen.try_recv().unwrap(), 9);
}

#[test]
fn shutting_down_the_executor_releases_pending_calls_even_before_the_driver_runs() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (transport, peer) = channel();
    let session = Session::with_executor(transport, Limits::default(), runtime.handle().clone());
    let c = DrawClient::new(Paint::client(session));
    let first = c.draw(9).enqueue().unwrap();
    drop(runtime);
    assert_eq!(first.wait(), Err(Error::Disconnected));
    assert!(peer.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_timed_out_local_handler_cannot_release_the_next_effect() {
    let (transport, mut peer) = channel();
    let c = DrawClient::new(Paint::client(Session::new(transport, Limits::default())));
    let (tx, mut seen) = mpsc::channel(2);
    let gate = Arc::new(Notify::new());
    let server = Server::new(Paint::server(Canvas(tx, gate)), Limits::default());
    let until = Instant::now() + Duration::from_secs(1);
    let stalled = c.draw(9).until(until.into()).enqueue().unwrap();
    let later = c.clear(9, 1).enqueue().unwrap();
    let pipe = peer.recv().await.unwrap();
    let serving = tokio::spawn(async move { server.serve(pipe).await });
    assert_eq!(seen.recv().await, Some(9));

    advance(Duration::from_secs(1)).await;
    assert!(matches!(stalled.await, Err(Error::Timeout | Error::Disconnected)));
    assert!(matches!(later.await, Err(Error::Timeout | Error::Disconnected)));
    assert_eq!(serving.await.unwrap(), Err(Error::Timeout));
    assert!(seen.is_empty());
    assert!(matches!(c.clear(9, 2).enqueue(), Err(Error::Disconnected)));
}

#[tokio::test(start_paused = true)]
async fn a_large_envelope_is_refused_before_taking_a_ticket_or_affecting_the_first_reply() {
    let (transport, mut peer) = channel();
    let session = Session::new(transport, Limits { frame_bytes: 128, ..Limits::default() });
    let api = Paint::client(session);
    let c = DrawClient::new(api.clone());
    let first = c.draw(9).enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let (ticket, start): (u64, Start) = pipe.read(128).await.unwrap();
    assert_eq!(ticket, 0);
    let ordered = encode((ticket, start)).unwrap();
    assert!(matches!(rrpc::decode::<Start>(&ordered), Err(Error::Malformed)));

    let key = rrpc::order::<Screen>(&9).unwrap();
    let oversize = api.request("Draw.draw", vec![0; 120], Some(key));
    assert!(matches!(rrpc::Call::<()>::new(api, oversize).enqueue(), Err(Error::TooLarge)));
    let next = c.clear(9, 1).enqueue().unwrap();
    let (ticket, _): (u64, Start) = pipe.read(128).await.unwrap();
    assert_eq!(ticket, 1);
    pipe.write((ticket, Frame::Reply(encode(Reply::new(9_u64)).unwrap())), 128).await.unwrap();
    assert_eq!(next.await, Ok(9));
    pipe.write((0_u64, Frame::Reply(encode(Reply::new(())).unwrap())), 128).await.unwrap();
    assert_eq!(first.await, Ok(()));
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_value_keeps_its_place_but_an_unknown_ticket_stops_the_sequence() {
    let (transport, mut peer) = channel();
    let c = DrawClient::new(Paint::client(Session::new(transport, Limits::default())));
    let first = c.draw(9).enqueue().unwrap();
    let second = c.clear(9, 1).enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let (a, _): (u64, Start) = pipe.read(4096).await.unwrap();
    let (b, _): (u64, Start) = pipe.read(4096).await.unwrap();

    pipe.write((a, Frame::Reply(vec![0xff])), 4096).await.unwrap();
    assert_eq!(first.await, Err(Error::Malformed));
    let third = c.draw(9).enqueue().unwrap();
    let (next, _): (u64, Start) = pipe.read(4096).await.unwrap();
    assert_eq!(next, 2);
    pipe.write((b, Frame::Reply(encode(Reply::new(9_u64)).unwrap())), 4096).await.unwrap();
    assert_eq!(second.await, Ok(9));

    pipe.write((next + 1, Frame::Reply(encode(Reply::new(())).unwrap())), 4096).await.unwrap();
    assert_eq!(third.await, Err(Error::Malformed));
    assert!(matches!(c.draw(9).enqueue(), Err(Error::Disconnected)));
    assert!(peer.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_prepared_call_rebinds_only_the_same_declaration_and_uses_the_new_wait() {
    let (old, mut original) = channel();
    let before = Instant::now();
    let client = Paint::client(Session::new(old, Limits::default())).until(before.into());
    let prepared = DrawClient::new(client).prepare_clear(9, 44).unwrap();
    assert!(matches!(original.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)));

    let (new, mut peer) = channel();
    let session = Session::new(new, Limits::default());
    let mut wrong = Paint::spec();
    wrong.direction = "Different";
    let mut changed = Paint::spec();
    changed.methods.retain(|m| m.name != "Draw.clear");
    for spec in [wrong, changed] {
        let destination = rrpc::Client::new(spec, session.clone());
        assert!(matches!(prepared.send_on(&destination).enqueue(), Err(Error::Incompatible)));
    }
    let until = before + Duration::from_secs(2);
    let client = DrawClient::new(Paint::client(session).until(until.into()));
    let result = prepared.send_on(&client).with_reply().enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let (number, request): (u64, Start) = pipe.read(4096).await.unwrap();
    assert_eq!(request.remaining, Duration::from_secs(2));
    assert!(request.id.as_ref() == Some(prepared.id()));
    assert_eq!(request.input, encode((9_u64, 44_u64)).unwrap());
    let reply = Reply::committed(9_u64, 11);
    pipe.write((number, Frame::Reply(encode(&reply).unwrap())), 4096).await.unwrap();
    assert_eq!(result.await, Ok(reply));
}
