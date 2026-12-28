use std::time::Duration;

use rrpc::{Admission, Change, Context, Error, Feed, Result, Update, encode};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, advance, timeout};

use crate::frame::{Frame, Start};
use crate::tests::{LIMIT, OPEN, READ, baseline, begin, channel, meter, ready_session};
use crate::{Channel, Limits, Pipe, Server, Session, Transport};

const SCAN: Duration = Duration::from_secs(15);

#[rrpc::service]
trait Stock {
    #[subscription(read_timeout = SCAN)]
    fn count() -> Admission<State<u64, u64>, u8>;

    #[subscription]
    fn inventory() -> Snapshot<u64>;

    #[subscription]
    fn lookup(id: u8) -> Admission<Snapshot<u64>, u8>;
}

#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = READ)]
trait Store: Stock {}

struct Scan {
    complete: oneshot::Sender<Result<(u64, u64)>>,
    changed: mpsc::Sender<u64>,
}

struct Counter(mpsc::Sender<Scan>);

impl Counter {
    fn scan(&self, changed: mpsc::Sender<u64>) -> impl Future<Output = Result<(u64, u64)>> + use<> {
        let (complete, result) = oneshot::channel();
        let scan = Scan { complete, changed };
        let scans = self.0.clone();
        async move {
            scans.try_send(scan).unwrap();
            result.await.unwrap()
        }
    }
}

struct Counts {
    changes: mpsc::Receiver<u64>,
    through: u64,
}

impl rrpc::FeedSource<u64> for Counts {
    async fn next(&mut self) -> Result<Change<u64>> {
        let value = self.changes.recv().await.ok_or(Error::Disconnected)?;
        self.through += 1;
        Ok(Change::Value { value, through: self.through })
    }
}

impl Stock for Counter {
    fn inventory(&self, cx: Context) -> impl Future<Output = Result<Feed<u64, ()>>> {
        assert!(!cx.watching());
        std::future::ready(Ok(Feed::deferred(self.scan(mpsc::channel(1).0))))
    }

    fn lookup(&self, cx: Context, id: u8) -> impl Future<Output = Result<Admission<Feed<u64, ()>, u8>>> {
        assert!(!cx.watching());
        let answer = if id == 1 { Admission::Accepted(Feed::new(42, 7)) } else { Admission::Refused(id) };
        std::future::ready(Ok(answer))
    }

    fn count(&self, _: Context) -> impl Future<Output = Result<Admission<Feed<u64, u64>, u8>>> {
        let (sender, changes) = mpsc::channel(1);
        let scan = self.scan(sender);
        let feed = Feed::deferred_with(async move {
            let (value, through) = scan.await?;
            Ok((value, through, Counts { changes, through }))
        });
        std::future::ready(Ok(Admission::Accepted(feed)))
    }
}

fn counter() -> (Session, StockClient, mpsc::Receiver<Scan>) {
    let limits = Limits { calls: 1, watches: 1, page_bytes: 1, ..Limits::default() };
    let (transport, peer) = channel();
    let (sender, scans) = mpsc::channel(1);
    tokio::spawn(Server::new(Store::server(Counter(sender)), limits).serve_pipes(peer));
    let session = ready_session(Store::spec(), &Channel::new(transport, limits));
    let client = StockClient::new(session.client());
    (session, client, scans)
}

#[tokio::test(start_paused = true)]
async fn finite_reads_use_the_full_page_budget_and_keep_typed_refusals() {
    let (_session, client, mut scans) = counter();
    let mut snapshot = tokio::spawn(client.inventory().at_least(7).snapshot());
    let scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    assert!(timeout((OPEN + READ) / 2, &mut snapshot).await.is_err());
    scan.complete.send(Ok((42, 7))).unwrap();
    assert_eq!(snapshot.await.unwrap(), Ok(42));

    let start = Instant::now();
    let pending = tokio::spawn(client.inventory().snapshot());
    let mut scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    assert_eq!(pending.await.unwrap(), Err(Error::Timeout));
    assert!(start.elapsed() >= READ && start.elapsed() < READ + Duration::from_millis(10));
    timeout(OPEN, scan.complete.closed()).await.unwrap();
    assert_eq!(client.lookup(1).at_least(8).snapshot().await, Err(Error::Lagged));
    assert_eq!(client.lookup(1).snapshot().await, Ok(Admission::Accepted(42)));
    assert_eq!(client.lookup(2).snapshot().await, Ok(Admission::Refused(2)));
}

#[tokio::test]
async fn raw_watches_of_finite_methods_are_refused_before_dispatch() {
    let (transport, peer) = channel();
    let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
    let client = session.client();
    let (sender, _scans) = mpsc::channel(1);
    tokio::spawn(Server::new(Store::server(Counter(sender)), Limits::default()).serve_pipes(peer));
    for (method, input) in [("Stock.inventory", encode(()).unwrap()), ("Stock.lookup", encode((1u8,)).unwrap())] {
        let request = client.request(method, input, None);
        let raw = rrpc::Read::<u64, ()>::new(client.clone(), request);
        assert!(matches!(timeout(OPEN, raw.watch()).await, Ok(Err(Error::Unsupported))));
    }
}

#[tokio::test(start_paused = true)]
async fn snapshots_and_watches_can_scan_past_registration_and_follow_after_the_last_page() {
    let (_session, client, mut scans) = counter();
    let mut snapshot = tokio::spawn(client.count().snapshot());
    let scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    assert!(timeout(Duration::from_secs(4), &mut snapshot).await.is_err());
    scan.complete.send(Ok((42, 7))).unwrap();
    assert_eq!(snapshot.await.unwrap(), Ok(Admission::Accepted(42)));

    let mut opening = tokio::spawn(client.count().at_least(7).watch());
    let scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    scan.changed.try_send(43).unwrap();
    assert!(timeout(READ * 2, &mut opening).await.is_err());
    scan.complete.send(Ok((42, 7))).unwrap();
    let Admission::Accepted(mut watch) = opening.await.unwrap().unwrap() else { panic!() };
    assert_eq!((watch.initial, watch.through()), (42, 7));
    assert!(watch.ready());
    assert!(matches!(timeout(OPEN, watch.next()).await, Ok(Ok(Update::Value(43)))));
    assert_eq!(watch.through(), 8);
    scan.changed.try_send(44).unwrap();
    assert!(matches!(timeout(OPEN, watch.next()).await, Ok(Ok(Update::Value(44)))));
    assert_eq!(watch.through(), 9);
    drop(watch);
    timeout(OPEN, scan.changed.closed()).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn cancelling_or_failing_a_registered_watch_releases_the_producer_and_both_slots() {
    let (_session, client, mut scans) = counter();
    let opening = tokio::spawn(client.count().watch());
    let mut scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    assert!(matches!(client.count().watch().await, Err(Error::Overloaded)));
    opening.abort();
    assert!(opening.await.is_err_and(|error| error.is_cancelled()));
    timeout(OPEN, scan.complete.closed()).await.unwrap();

    for (result, expected) in [(Err(Error::Internal), Error::Internal), (Ok((42, 6)), Error::Lagged)] {
        let opening = tokio::spawn(client.count().at_least(7).watch());
        let scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
        scan.complete.send(result).unwrap();
        assert!(matches!(opening.await.unwrap(), Err(error) if error == expected));
    }
}

#[tokio::test(start_paused = true)]
async fn the_server_sends_registration_before_polling_and_charges_that_wait_to_the_scan() {
    let (transport, mut incoming) = channel();
    let mut pipe = transport.open().await.unwrap();
    let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
    let client = session.client();
    let request = client.request("Stock.count", encode(()).unwrap(), None).unwrap();
    pipe.write(Start::new(&request, READ), LIMIT).await.unwrap();
    let (sender, mut scans) = mpsc::channel(1);
    let server = Server::new(Store::server(Counter(sender)), Limits::default());

    // Block the registration frame after its first byte.
    let mut peer = incoming.recv().await.unwrap();
    let (writer, reader) = tokio::io::duplex(1);
    peer.send = Some(Box::new(writer));
    pipe.recv = Box::new(reader);
    let start = Instant::now();
    let serving = tokio::spawn(async move { server.serve(peer).await });
    assert!(timeout(OPEN / 2, scans.recv()).await.is_err());
    assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Registered)));
    let scan = timeout(OPEN, scans.recv()).await.unwrap().unwrap();
    assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Failed(Error::Timeout))));
    assert!(start.elapsed() >= READ && start.elapsed() < READ + Duration::from_millis(10));
    assert!(scan.complete.is_closed());
    serving.await.unwrap().unwrap();
}

async fn request(peer: &mut mpsc::Receiver<Pipe>) -> Pipe {
    let mut pipe = timeout(OPEN, peer.recv()).await.unwrap().unwrap();
    let start: Start = pipe.read(LIMIT).await.unwrap();
    assert_eq!(start.remaining, SCAN);
    pipe
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_never_registers_times_out_at_the_open_deadline() {
    let (transport, mut peer) = channel();
    let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
    let client = StockClient::new(session.client());
    let start = Instant::now();
    let opening = tokio::spawn(client.count().watch());
    let _silent = request(&mut peer).await;

    assert!(matches!(opening.await.unwrap(), Err(Error::Timeout)));
    assert!(start.elapsed() >= OPEN && start.elapsed() < OPEN + Duration::from_millis(10));
}

#[tokio::test(start_paused = true)]
async fn neither_registration_nor_the_baseline_header_restarts_the_read_deadline() {
    let (transport, mut peer) = channel();
    let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
    let client = StockClient::new(session.client());
    for partial in [false, true] {
        let start = Instant::now();
        let mut opening = tokio::spawn(client.count().watch());
        let mut pipe = request(&mut peer).await;
        advance(Duration::from_secs(2)).await;
        pipe.write(Frame::Registered, LIMIT).await.unwrap();
        if partial {
            assert!(timeout(READ, &mut opening).await.is_err());
            pipe.write(Frame::Accepted { through: 7, size: 2 }, LIMIT).await.unwrap();
            pipe.write(Frame::Page(vec![24]), LIMIT).await.unwrap();
        }
        assert!(matches!(opening.await.unwrap(), Err(Error::Timeout)));
        assert!(start.elapsed() >= SCAN && start.elapsed() < SCAN + Duration::from_millis(10));
    }
}

#[tokio::test(start_paused = true)]
async fn only_acceptance_or_failure_can_follow_registration() {
    let (transport, mut peer) = channel();
    let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
    let client = StockClient::new(session.client());
    for frame in [
        Frame::Registered,
        Frame::Refused(encode(2u8).unwrap()),
        Frame::Reply(vec![]),
        Frame::Progress(7),
        Frame::Page(vec![1]),
        Frame::Value(vec![1], 7),
    ] {
        let opening = tokio::spawn(client.count().snapshot());
        let mut pipe = request(&mut peer).await;
        pipe.write(Frame::Registered, LIMIT).await.unwrap();
        pipe.write(frame, LIMIT).await.unwrap();
        assert_eq!(opening.await.unwrap(), Err(Error::Malformed));
    }
}

#[tokio::test(start_paused = true)]
async fn registration_during_recovery_leaves_the_watch_stale_and_keeps_its_floor() {
    let (_session, client, mut peer) = meter(Limits::default());
    let (watch, (_, mut original)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 7));
    let mut watch = watch.unwrap();
    original.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let request: Start = pipe.read(LIMIT).await.unwrap();
    assert_eq!(request.minimum, Some(7));

    pipe.write(Frame::Registered, LIMIT).await.unwrap();
    assert!(timeout(OPEN, watch.next()).await.is_err());
    assert!(!watch.ready());
    pipe.write(Frame::Accepted { through: 6, size: 1 }, LIMIT).await.unwrap();
    assert!(matches!(watch.next().await, Err(Error::Lagged)));
    assert_eq!(watch.through(), 7);
}

#[tokio::test(start_paused = true)]
async fn registration_is_invalid_in_a_unary_reply_a_page_or_an_update() {
    let (_session, client, mut peer) = meter(Limits::default());
    let call = client.measure().enqueue().unwrap();
    let mut pipe = peer.recv().await.unwrap();
    let _: Start = pipe.read(LIMIT).await.unwrap();
    pipe.write(Frame::Registered, LIMIT).await.unwrap();
    assert_eq!(call.await, Err(Error::Malformed));

    let snapshot = tokio::spawn(client.gauge().snapshot());
    let (_, mut pipe) = begin(&mut peer, 1, 1).await;
    pipe.write(Frame::Registered, LIMIT).await.unwrap();
    assert_eq!(snapshot.await.unwrap(), Err(Error::Malformed));

    let (watch, (_, mut pipe)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 1));
    let mut watch = watch.unwrap();
    pipe.write(Frame::Registered, LIMIT).await.unwrap();
    assert!(matches!(watch.next().await, Err(Error::Malformed)));
    assert_eq!(watch.through(), 1);
}

#[tokio::test(start_paused = true)]
async fn delayed_dispatch_uses_the_original_registration_and_scan_deadlines() {
    for remaining in [OPEN / 2, READ, SCAN * 2] {
        let (transport, mut incoming) = channel();
        let mut pipe = transport.open().await.unwrap();
        let session = ready_session(Store::spec(), &Channel::new(transport, Limits::default()));
        let client = session.client();
        let request = client.request("Stock.count", encode(()).unwrap(), None).unwrap();
        let peer = incoming.recv().await.unwrap();
        let start = Instant::now();
        let mut router = rrpc::Router::new(Store::spec());
        router.register("Stock.count", move |cx, _| {
            assert!(start.elapsed() >= OPEN / 4);
            assert_eq!(cx.open_deadline(), (start + remaining.min(OPEN)).into_std());
            Box::pin(async move {
                Feed::<u64, u64>::deferred(async move {
                    assert_eq!(cx.deadline(), (start + remaining.min(SCAN)).into_std());
                    Ok((42, 7))
                })
                .response()
            })
        });
        let server = Server::new(router, Limits::default());
        let (result, ()) = tokio::join!(biased; server.serve(peer), async {
            advance(OPEN / 4).await;
            pipe.write(Start::new(&request, remaining), LIMIT).await.unwrap();
            assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Registered)));
            assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Accepted { through: 7, .. })));
            assert!(matches!(pipe.read(LIMIT).await, Ok(Frame::Page(_))));
        });
        result.unwrap();
    }
}
