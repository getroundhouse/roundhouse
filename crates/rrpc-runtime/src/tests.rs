use std::time::Duration;

use rrpc::{Error, Reply, Task, Update, encode};
use tokio::io::{AsyncWriteExt, duplex, split};
use tokio::sync::mpsc;

use crate::frame::{Frame, Start};
use crate::{Limits, Pipe, Session, Transport};

pub(super) const OPEN: Duration = Duration::from_secs(3);
pub(super) const READ: Duration = Duration::from_secs(5);
pub(super) const LIMIT: usize = 4096;

#[rrpc::service]
pub(super) trait Meter {
    #[subscription]
    fn gauge() -> State<u64, u64>;

    #[subscription(read_timeout = READ)]
    fn history() -> State<u64, u64>;

    #[rpc(timeout = READ, retry = safe)]
    fn measure() -> Query<u64>;
}

#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = READ)]
trait Panel: Meter {}

pub(crate) struct Peer(mpsc::Sender<Pipe>);

impl Transport for Peer {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            // The peer can close its request reader before its reply reaches the caller.
            let (send, input) = duplex(LIMIT);
            let (output, recv) = duplex(LIMIT);
            self.0.send(Pipe::new(output, input)).await.map_err(|_| Error::Disconnected)?;
            Ok(Pipe::new(send, recv))
        })
    }
}

pub(crate) fn channel() -> (Peer, mpsc::Receiver<Pipe>) {
    let (tx, rx) = mpsc::channel(2);
    (Peer(tx), rx)
}

pub(super) fn meter(limits: Limits) -> (Session, MeterClient, mpsc::Receiver<Pipe>) {
    let (transport, peer) = channel();
    let session = Session::new(transport, limits);
    (session.clone(), MeterClient::new(Panel::client(session)), peer)
}

pub(super) async fn begin(peer: &mut mpsc::Receiver<Pipe>, through: u64, size: u64) -> (Start, Pipe) {
    let mut stream = peer.recv().await.unwrap();
    let request = stream.read(LIMIT).await.unwrap();
    stream.write(Frame::Accepted { through, size }, LIMIT).await.unwrap();
    (request, stream)
}

pub(super) async fn baseline(peer: &mut mpsc::Receiver<Pipe>, through: u64) -> (Start, Pipe) {
    let (request, mut stream) = begin(peer, through, 1).await;
    stream.write(Frame::Page(vec![1]), LIMIT).await.unwrap();
    (request, stream)
}

#[tokio::test(start_paused = true)]
async fn quiet_watch_outlives_its_client_but_partial_frames_time_out() {
    for partial in [vec![0], vec![0, 0, 0, 4, 1]] {
        let (session, client, mut peer) = meter(Limits::default());
        let (watch, (_, mut pipe)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 1));
        let mut watch = watch.unwrap();
        drop(client);
        drop(session);
        tokio::time::advance(READ * 100).await;

        pipe.write(Frame::Progress(3), LIMIT).await.unwrap();
        assert!(matches!(watch.next().await, Ok(Update::Progress)));
        pipe.send.as_mut().unwrap().write_all(&partial).await.unwrap();
        assert!(matches!(watch.next().await, Err(Error::Timeout)));
        assert_eq!(watch.through(), 3);
    }
}

#[tokio::test(start_paused = true)]
async fn malformed_update_invalidates_the_watch_before_later_progress() {
    let (_session, client, mut peer) = meter(Limits::default());
    let (watch, (_, mut pipe)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 1));
    let mut watch = watch.unwrap();
    pipe.write(Frame::Value(vec![0xff], 2), LIMIT).await.unwrap();
    pipe.write(Frame::Progress(3), LIMIT).await.unwrap();

    assert!(matches!(watch.next().await, Err(Error::Malformed)));
    assert!(watch.next().await.is_err());
    assert_eq!(watch.through(), 1);
}

#[tokio::test(start_paused = true)]
async fn registration_and_all_pages_share_the_original_deadline() {
    let (_session, client, mut peer) = meter(Limits::default());
    let read = tokio::spawn(client.gauge().snapshot());
    let mut pipe = peer.recv().await.unwrap();
    let _: Start = pipe.read(LIMIT).await.unwrap();
    tokio::time::advance(OPEN.checked_sub(Duration::from_millis(10)).unwrap()).await;
    pipe.write(Frame::Accepted { through: 5, size: 2 }, LIMIT).await.unwrap();
    pipe.write(Frame::Page(vec![24]), LIMIT).await.unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(READ.checked_sub(OPEN).unwrap() + Duration::from_millis(20)).await;
    tokio::task::yield_now().await;
    let _ = pipe.write(Frame::Page(vec![42]), LIMIT).await;
    assert_eq!(read.await.unwrap(), Err(Error::Timeout));
}

#[tokio::test(start_paused = true)]
async fn a_finite_snapshot_with_a_read_override_frees_the_server_slot_at_the_open_deadline() {
    let mut router = rrpc::Router::new(Panel::spec());
    router.register("Meter.history", |cx, _| {
        assert!(!cx.watching());
        assert_eq!(cx.method().timeout, Some(READ));
        Box::pin(std::future::pending())
    });
    router.register("Meter.measure", |_, _| Box::pin(async { Ok(rrpc::Response::Reply(encode(Reply::new(7_u64))?)) }));
    let limits = Limits { calls: 1, ..Limits::default() };
    let server = crate::Server::new(router, limits);
    let (transport, mut incoming) = channel();
    // Keep the first stream open so a client timeout cannot end the server's wait.
    let mut pipe = transport.open().await.unwrap();
    let client = Panel::client(Session::new(transport, limits));
    let request = client.request("Meter.history", encode(()).unwrap(), None).unwrap();
    pipe.write(Start::new(&request, READ), LIMIT).await.unwrap();
    let start = tokio::time::Instant::now();
    let serving = server.serve(incoming.recv().await.unwrap());
    tokio::time::timeout(OPEN + Duration::from_millis(10), serving).await.unwrap().unwrap();
    assert!(start.elapsed() >= OPEN);
    assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Failed(Error::Timeout))));

    let next = MeterClient::new(client).measure().enqueue().unwrap();
    server.serve(incoming.recv().await.unwrap()).await.unwrap();
    assert_eq!(next.await, Ok(7));
}

#[tokio::test(start_paused = true)]
async fn replacement_preserves_a_partially_delivered_baselines_floor() {
    let (session, client, mut peer) = meter(Limits::default());
    let read = tokio::spawn(client.gauge().at_least(3).watch());
    let (request, mut first) = begin(&mut peer, 7, 2).await;
    assert_eq!(request.minimum, Some(3));
    first.write(Frame::Page(vec![24]), LIMIT).await.unwrap();
    tokio::task::yield_now().await;

    let (replacement, mut peer) = channel();
    session.replace(replacement).unwrap();
    let (request, _second) = begin(&mut peer, 6, 1).await;
    assert_eq!(request.minimum, Some(7));
    assert!(matches!(read.await.unwrap(), Err(Error::Lagged)));
}

#[tokio::test(start_paused = true)]
async fn a_gap_relists_from_the_last_progress_and_refuses_oversized_snapshots() {
    let (_session, client, mut peer) = meter(Limits { snapshot_bytes: 2, ..Limits::default() });
    let (watch, (_, mut first)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 1));
    let mut watch = watch.unwrap();
    first.write(Frame::Progress(5), LIMIT).await.unwrap();
    assert!(matches!(watch.next().await, Ok(Update::Progress)));
    first.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let (request, mut second) = baseline(&mut peer, 6).await;
    assert_eq!(request.minimum, Some(5));
    assert!(matches!(watch.next().await, Ok(Update::Replace(1))));

    second.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let (_, _third) = begin(&mut peer, 7, 3).await;
    assert!(matches!(watch.next().await, Err(Error::TooLarge)));
    assert_eq!(watch.through(), 6);
}

#[tokio::test(start_paused = true)]
async fn malformed_or_missing_reply_releases_capacity_for_the_next_exchange() {
    let (_session, client, mut peer) = meter(Limits { calls: 1, ..Limits::default() });
    let first = tokio::spawn({
        let c = client.clone();
        async move { c.measure().await }
    });
    let _stalled = peer.recv().await.unwrap();
    assert_eq!(client.measure().await, Err(Error::Overloaded));
    assert_eq!(first.await.unwrap(), Err(Error::Timeout));

    for (reply, expected) in [(vec![255], Err(Error::Malformed)), (encode(Reply::new(7u64)).unwrap(), Ok(7))] {
        let (result, ()) = tokio::join!(client.measure().into_future(), async {
            let mut pipe = peer.recv().await.unwrap();
            let _: Start = pipe.read(LIMIT).await.unwrap();
            pipe.write(Frame::Reply(reply), LIMIT).await.unwrap();
        });
        assert_eq!(result, expected);
    }
}

#[test]
fn checking_a_reply_accounts_for_the_envelope_at_a_length_boundary() {
    let reply = Reply::committed("x".repeat(256), 44);
    let mut method = Panel::spec().method("Meter.measure").unwrap();
    let frame = Frame::Reply(encode(&reply).unwrap());
    for (ordered, bytes) in [(false, encode(&frame).unwrap()), (true, encode((u64::MAX, &frame)).unwrap())] {
        method.ordered = ordered;
        let mut limits = Limits { frame_bytes: bytes.len(), ..Limits::default() };
        assert!(limits.check_reply(method, &reply).is_ok());
        limits.frame_bytes -= 1;
        assert_eq!(limits.check_reply(method, &reply), Err(Error::TooLarge));
    }
}

#[rrpc::service]
trait Pictures {
    #[subscription]
    fn frame() -> Admission<Live<String, String>, u8>;
}

#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = READ)]
trait Display: Pictures {}

struct Camera(std::sync::atomic::AtomicUsize);

impl Pictures for Camera {
    fn frame(
        &self,
        _: rrpc::Context,
    ) -> impl Future<Output = rrpc::Result<rrpc::Admission<rrpc::Feed<String, String>, u8>>> + Send {
        use rrpc::{Admission, Change, Feed};
        std::future::ready(Ok(match self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
            0 => Admission::Refused(7),
            1 => Admission::Accepted(
                Feed::new("initial".to_owned(), 1)
                    .follow(|| async { Ok(Change::Value { value: "x".repeat(LIMIT), through: 2 }) }),
            ),
            _ => Admission::Accepted(Feed::new("recovered".to_owned(), 2)),
        }))
    }
}

#[tokio::test(start_paused = true)]
async fn a_refusal_or_a_ready_feed_still_sends_its_original_first_frame() {
    let (transport, mut peer) = channel();
    let mut refused = transport.open().await.unwrap();
    let mut ready = transport.open().await.unwrap();
    let limits = Limits::default();
    let client = Display::client(Session::new(transport, limits));
    let server = crate::Server::new(Display::server(Camera(std::sync::atomic::AtomicUsize::new(0))), limits);
    let request = client.request("Pictures.frame", encode(()).unwrap(), None).unwrap();
    for pipe in [&mut refused, &mut ready] {
        pipe.write(Start::new(&request, READ), LIMIT).await.unwrap();
        server.serve(peer.recv().await.unwrap()).await.unwrap();
    }

    assert!(matches!(refused.read(LIMIT).await, Ok(Frame::Refused(reason)) if reason == [7]));
    assert!(matches!(ready.read(LIMIT).await, Ok(Frame::Accepted { through: 1, .. })));
}

#[tokio::test(start_paused = true)]
async fn a_refusal_creates_no_reader_and_a_large_delta_requests_a_fresh_picture() {
    let limits = Limits { frame_bytes: 256, watches: 1, ..Limits::default() };
    let (transport, mut peer) = channel();
    let client = PicturesClient::new(Display::client(Session::new(transport, limits)));
    let server = crate::Server::new(Display::server(Camera(std::sync::atomic::AtomicUsize::new(0))), limits);
    tokio::spawn(async move {
        while let Some(pipe) = peer.recv().await {
            let server = server.clone();
            tokio::spawn(async move { server.serve(pipe).await.unwrap() });
        }
    });
    assert!(matches!(client.frame().watch().await.unwrap(), rrpc::Admission::Refused(7)));
    let rrpc::Admission::Accepted(mut watch) = client.frame().watch().await.unwrap() else { panic!() };
    assert_eq!(watch.initial, "initial");
    assert!(matches!(watch.next().await, Ok(Update::Replace(image)) if image=="recovered"));
    assert_eq!(watch.through(), 2);
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_reply_closes_the_stream_without_completing_it_with_an_error_frame() {
    use rrpc::{Response, Router};

    let body = encode(Reply::new(42u64)).unwrap();
    let capacity = 4 + encode(Frame::Reply(body.clone())).unwrap().len() - 1;
    let mut router = Router::new(Panel::spec());
    router.register("Meter.measure", move |_, _| {
        let body = body.clone();
        Box::pin(async { Ok(Response::Reply(body)) })
    });
    let server = crate::Server::new(router, Limits::default());
    for name in ["Meter.measure", "Meter.unknown"] {
        // Leave the last byte of the reply blocked until the server times out.
        let (a, b) = duplex(capacity);
        let (rx, tx) = split(a);
        let mut client = Pipe::new(tx, rx);
        let (rx, tx) = split(b);
        let server = server.clone();
        let mut serving = tokio::spawn(async move { server.serve(Pipe::new(tx, rx)).await });
        let request = Start {
            direction: "Panel".to_owned(),
            name: name.to_owned(),
            input: vec![],
            id: None,
            minimum: None,
            watching: false,
            remaining: READ,
            incremental: None,
        };
        client.write(request, LIMIT).await.unwrap();
        let done = tokio::time::timeout(READ + Duration::from_secs(1), &mut serving).await;
        let result = client.read::<Frame>(LIMIT).await;
        if name == "Meter.measure" {
            assert!(matches!(result, Err(Error::Disconnected)), "truncated frame was completed");
            assert_eq!(done.unwrap().unwrap(), Err(Error::Timeout));
        } else {
            assert!(matches!(result, Ok(Frame::Failed(Error::Unsupported))));
            done.unwrap().unwrap().unwrap();
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_recovery_refusal_ends_the_watch_without_advancing_and_a_new_open_returns_the_reason() {
    let (transport, mut peer) = channel();
    let session = Session::new(transport, Limits::default());
    let camera = PicturesClient::new(Display::client(session.clone()));
    let (opened, _original) = tokio::join!(camera.frame().watch(), async {
        let bytes = encode("ready").unwrap();
        let (_, mut pipe) = begin(&mut peer, 4, bytes.len() as u64).await;
        pipe.write(Frame::Page(bytes), LIMIT).await.unwrap();
        pipe
    });
    let rrpc::Admission::Accepted(mut watch) = opened.unwrap() else { panic!() };
    let (replacement, mut peer) = channel();
    session.replace(replacement).unwrap();
    assert!(!watch.ready());
    tokio::spawn(async move {
        for _ in 0..2 {
            let mut pipe = peer.recv().await.unwrap();
            let _: Start = pipe.read(LIMIT).await.unwrap();
            pipe.write(Frame::Refused(encode(9u8).unwrap()), LIMIT).await.unwrap();
        }
    });
    assert!(matches!(watch.next().await, Err(Error::Unavailable)));
    assert!(!watch.ready());
    assert!(matches!(watch.next().await, Err(Error::Disconnected)));
    assert_eq!(watch.through(), 4);
    assert!(matches!(camera.frame().watch().await.unwrap(), rrpc::Admission::Refused(9)));
}

#[test]
fn cancelling_an_opening_read_restores_the_callers_runtime_and_releases_capacity() {
    use std::task::{Context, Waker};

    use tokio::runtime::{Builder, Handle};

    let caller = Builder::new_current_thread().build().unwrap();
    let host = Builder::new_current_thread().enable_time().build().unwrap();
    for configured in [true, false] {
        let (peer, _server) = channel();
        let limits = Limits { calls: 1, watches: 1, ..Limits::default() };
        let (session, ambient) = if configured {
            (Session::with_executor(peer, limits, host.handle().clone()), &caller)
        } else {
            (Session::new(peer, limits), &host)
        };
        let _entered = ambient.enter();
        let client = MeterClient::new(Panel::client(session.clone()));
        let mut opening = Box::pin(client.gauge().watch());
        assert!(opening.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        assert_eq!(Handle::current().id(), ambient.handle().id());
        assert_eq!(session.watches.available_permits(), 0);
        drop(opening);
        assert_eq!(session.watches.available_permits(), 1);
        assert_eq!(session.calls.available_permits(), 1);
    }
}
