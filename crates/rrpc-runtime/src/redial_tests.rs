use std::task::{Context, Waker};

use rrpc::{Cursor, Error, History, ProcessingError, Update, encode};
use tokio::sync::mpsc;
use tokio::time::{Instant, advance};
use waiting::task::{for_signal, wait};

use crate::frame::{Frame, Start};
use crate::replay_tests::{RunsClient, Worker, connect, publish};
use crate::tests::{LIMIT, OPEN, READ, authenticate, baseline, begin, channel, ready_session};
use crate::{Channel, Limits, Pipe, Publishers, Session};

#[rrpc::service]
trait Readings {
    #[subscription]
    fn gauge() -> State<u64, u64>;

    #[subscription]
    fn picture() -> Live<u64, u64>;

    #[rpc(timeout = READ)]
    fn measure() -> Query<u64>;
}

#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = READ)]
trait Panel: Readings {}

fn limits() -> Limits {
    Limits { calls: 1, watches: 1, ..Limits::default() }
}

fn offline() -> (Session, ReadingsClient) {
    let session = Session::new(Panel::spec());
    let client = ReadingsClient::new(session.client());
    (session, client)
}

fn dial(session: &mut Session) -> mpsc::Receiver<Pipe> {
    let (transport, peer) = channel();
    authenticate(session, transport, limits());
    peer
}

#[tokio::test(start_paused = true)]
async fn only_watches_wait_offline_and_a_partial_open_starts_over_with_the_callers_minimum() {
    let (mut session, client) = offline();
    let mut opening = std::pin::pin!(client.gauge().at_least(3).watch());
    let mut cx = Context::from_waker(Waker::noop());
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    advance(READ * 100).await;
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    assert_eq!(client.gauge().snapshot().await, Err(Error::Disconnected));
    assert!(matches!(client.measure().enqueue(), Err(Error::Disconnected)));

    let mut peer = dial(&mut session);
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    let (request, mut partial) = begin(&mut peer, 100, 2).await;
    assert_eq!((request.minimum, request.remaining), (Some(3), READ));
    partial.write(Frame::Page(vec![24]), LIMIT).await.unwrap();
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    session.disconnected();
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    advance(READ * 100).await;
    let mut peer = dial(&mut session);

    let (opened, (request, _pipe)) = tokio::join!(opening, baseline(&mut peer, 3));
    assert_eq!((request.minimum, request.remaining), (Some(3), READ));
    let watch = opened.unwrap();
    assert_eq!((watch.initial, watch.through()), (1, 3));
}

#[tokio::test(start_paused = true)]
async fn redial_during_a_partial_baseline_still_rejects_a_revision_below_the_explicit_minimum() {
    let (mut session, client) = offline();
    let mut peer = dial(&mut session);
    let mut opening = std::pin::pin!(client.gauge().at_least(3).watch());
    let mut cx = Context::from_waker(Waker::noop());
    assert!(opening.as_mut().poll(&mut cx).is_pending());
    let (request, mut first) = begin(&mut peer, 7, 2).await;
    assert_eq!(request.minimum, Some(3));
    first.write(Frame::Page(vec![24]), LIMIT).await.unwrap();
    assert!(opening.as_mut().poll(&mut cx).is_pending());

    session.disconnected();
    let mut peer = dial(&mut session);
    let (read, (request, _second)) = tokio::join!(opening, begin(&mut peer, 2, 1));
    assert_eq!(request.minimum, Some(3));
    assert!(matches!(read, Err(Error::Lagged)));
}

#[tokio::test(start_paused = true)]
async fn an_explicit_deadline_includes_time_offline_and_still_caps_a_new_dial() {
    for reconnect in [false, true] {
        let (mut session, client) = offline();
        let deadline = Instant::now() + READ * 3;
        let mut opening = std::pin::pin!(client.gauge().until(deadline.into_std()).watch());
        let mut cx = Context::from_waker(Waker::noop());
        assert!(opening.as_mut().poll(&mut cx).is_pending());
        advance((READ * 3).checked_sub(OPEN / 2).unwrap()).await;
        let mut peer = reconnect.then(|| dial(&mut session));
        assert!(opening.as_mut().poll(&mut cx).is_pending());
        let _pipe = if let Some(peer) = &mut peer {
            let (start, pipe) = begin(peer, 10, 1).await;
            assert_eq!(start.remaining, OPEN / 2);
            Some(pipe)
        } else {
            None
        };
        advance(OPEN / 2).await;
        assert!(matches!(opening.as_mut().poll(&mut cx), std::task::Poll::Ready(Err(Error::Timeout))));
    }
}

#[tokio::test(start_paused = true)]
async fn a_redial_discards_queued_values_and_restarts_state_and_live_revisions_but_a_gap_does_not() {
    let (mut session, client) = offline();
    for read in [client.gauge(), client.picture()] {
        let mut peer = dial(&mut session);
        let (opened, (_, mut pipe)) = tokio::join!(read.watch(), baseline(&mut peer, 100));
        let mut watch = opened.unwrap();

        // The registration at 101 proves the unread, malformed value is already queued.
        pipe.write(Frame::Value(vec![0xff], 101), LIMIT).await.unwrap();
        pipe.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
        let (retry, _partial) = for_signal("relist after a gap", begin(&mut peer, 102, 1)).await;
        assert_eq!(retry.minimum, Some(101));
        session.disconnected();
        assert!(!watch.ready());
        advance(READ * 100).await;
        let mut peer = dial(&mut session);
        let (request, mut fresh) = for_signal("new history", baseline(&mut peer, 1)).await;
        assert_eq!((request.minimum, request.remaining), (None, READ));
        assert!(matches!(for_signal("replacement", watch.next()).await, Ok(Update::Replace(1))));
        assert_eq!(watch.through(), 1);
        assert!(watch.ready());

        fresh.write(Frame::Progress(2), LIMIT).await.unwrap();
        assert!(matches!(watch.next().await, Ok(Update::Progress)));
        fresh.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
        let (retry, _low) = for_signal("same history", begin(&mut peer, 1, 1)).await;
        assert_eq!(retry.minimum, Some(2));
        assert!(matches!(watch.next().await, Err(Error::Lagged)));
        assert_eq!(watch.through(), 2);
        session.disconnected();
    }
}

#[tokio::test(start_paused = true)]
async fn a_complete_replacement_cannot_go_below_an_explicit_floor() {
    let (mut session, client) = offline();
    let mut peer = dial(&mut session);
    let (opened, _old) = tokio::join!(client.gauge().at_least(4).watch(), baseline(&mut peer, 100));
    let mut watch = opened.unwrap();

    session.disconnected();
    let mut peer = dial(&mut session);
    let (request, _low) = for_signal("new baseline", begin(&mut peer, 3, 1)).await;
    assert_eq!(request.minimum, Some(4));
    assert!(matches!(watch.next().await, Err(Error::Lagged)));
    assert_eq!(watch.through(), 100);
}

#[tokio::test(start_paused = true)]
async fn ending_while_offline_releases_the_watch_even_when_a_queued_value_has_no_reader() {
    let (mut session, client) = offline();
    let (transport, mut peer) = channel();
    let pinned = authenticate(&mut session, transport, limits());
    let (opened, (_, mut pipe)) = tokio::join!(client.gauge().watch(), baseline(&mut peer, 5));
    let mut watch = opened.unwrap();
    pipe.write(Frame::Progress(6), LIMIT).await.unwrap();
    pipe.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let _retry = for_signal("recovery", peer.recv()).await.unwrap();
    session.disconnected();
    session.end(Error::Unauthorized);

    wait("reader released its slot", || pinned.watches.available_permits() == 1).await;
    assert!(matches!(watch.next().await, Err(Error::Unauthorized)));
    assert_eq!(watch.through(), 5);
    assert!(matches!(client.gauge().watch().await, Err(Error::Unauthorized)));
}

#[tokio::test(start_paused = true)]
async fn a_processing_watch_resumes_at_the_committed_cursor_and_rejects_a_new_source() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    let mut session = Session::new(Worker::spec());
    let client = RunsClient::new(session.client());
    authenticate(&mut session, connect(&rpc), limits());
    let (tx, mut rx) = mpsc::channel(2);
    let mut watch = client
        .events(1)
        .process_with(move |event| {
            tx.try_send(event.cursor()).unwrap();
            std::future::ready(Ok(()))
        })
        .watch()
        .await
        .unwrap();
    let first = publish(&rpc, 1);
    assert_eq!(for_signal("committed event", watch.next()).await, Ok(first));
    assert_eq!(rx.recv().await, Some(first));

    session.disconnected();
    advance(READ * 100).await;
    let second = publish(&rpc, 1);
    let (transport, mut peer) = channel();
    authenticate(&mut session, transport, limits());
    let bytes = encode(History::<String, u64> { after: first, events: vec![] }).unwrap();
    let (start, mut pipe) = for_signal("resuming events", begin(&mut peer, second.through, bytes.len() as u64)).await;
    assert_eq!(start.minimum, Some(first.through));
    pipe.write(Frame::Page(bytes), LIMIT).await.unwrap();
    assert_eq!(for_signal("repeat acknowledgement", pipe.read::<Cursor>(LIMIT)).await.unwrap(), first);
    pipe.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let mut retry = for_signal("resuming after a gap", peer.recv()).await.unwrap();
    assert_eq!(retry.read::<Start>(LIMIT).await.unwrap().minimum, Some(first.through));

    session.disconnected();
    authenticate(&mut session, connect(&rpc), limits());
    assert_eq!(for_signal("next committed event", rx.recv()).await, Some(second));
    for_signal("acknowledgement", rpc.flush()).await.unwrap();
    while watch.cursor() != second {
        for_signal("commit progress", watch.next()).await.unwrap();
    }

    let other = Publishers::new(LIMIT, Limits::default());
    publish(&other, 1);
    publish(&other, 1);
    session.disconnected();
    authenticate(&mut session, connect(&other), limits());
    assert_eq!(for_signal("new source", watch.next()).await, Err(ProcessingError::Exchange(Error::GenerationLost)));
    assert_eq!(watch.cursor(), second);
}

#[tokio::test(start_paused = true)]
async fn a_stalled_registration_or_a_lost_stream_on_an_active_dial_still_times_out() {
    for (lost, limit) in [(false, OPEN), (true, READ)] {
        let (mut session, client) = offline();
        let mut peer = dial(&mut session);
        let mut opening = std::pin::pin!(client.gauge().watch());
        let mut cx = Context::from_waker(Waker::noop());
        assert!(opening.as_mut().poll(&mut cx).is_pending());
        let mut held = peer.recv().await;
        if lost {
            drop(held.take());
        }
        assert!(opening.as_mut().poll(&mut cx).is_pending());
        advance(limit / 2).await;
        assert!(opening.as_mut().poll(&mut cx).is_pending());
        advance(limit / 2).await;
        assert!(matches!(opening.as_mut().poll(&mut cx), std::task::Poll::Ready(Err(Error::Timeout))));
    }
}

#[tokio::test(start_paused = true)]
async fn a_permanent_end_stops_a_blocked_event_handler_and_releases_its_slot() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    let mut session = Session::new(Worker::spec());
    let client = RunsClient::new(session.client());
    let pinned = authenticate(&mut session, connect(&rpc), limits());
    let (started, mut entered) = mpsc::channel(1);
    let mut watch = client
        .events(1)
        .process_with(move |_| {
            started.try_send(()).unwrap();
            std::future::pending()
        })
        .watch()
        .await
        .unwrap();
    publish(&rpc, 1);
    for_signal("handler started", entered.recv()).await.unwrap();
    session.end(Error::Unauthorized);

    wait("processing slot released", || pinned.watches.available_permits() == 1).await;
    assert_eq!(watch.next().await, Err(ProcessingError::Exchange(Error::Unauthorized)));
    assert_eq!(watch.cursor().through, 0);
}

fn attach(owner: &mut Session) -> (Session, ReadingsClient, mpsc::Receiver<Pipe>) {
    let (transport, peer) = channel();
    let pinned = Channel::new(transport, limits());
    owner.authenticated(&pinned).unwrap();
    let other = ready_session(Panel::spec(), &pinned);
    let client = ReadingsClient::new(other.client());
    (other, client, peer)
}

#[tokio::test(start_paused = true)]
async fn opening_and_reopening_a_watch_share_the_dials_call_and_watch_limits() {
    let mut owner = Session::new(Panel::spec());
    let client = ReadingsClient::new(owner.client());
    assert!(matches!(client.measure().enqueue(), Err(Error::Disconnected)));
    let (_other_session, other, mut peer) = attach(&mut owner);
    drop(client.measure().enqueue().unwrap());
    let mut opening = std::pin::pin!(client.gauge().watch());
    assert!(opening.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
    let (_, mut first) = begin(&mut peer, 10, 1).await;
    assert!(matches!(client.measure().enqueue(), Err(Error::Overloaded)));
    assert!(matches!(other.measure().enqueue(), Err(Error::Overloaded)));
    first.write(Frame::Page(vec![1]), LIMIT).await.unwrap();
    let mut watch = opening.await.unwrap();
    assert!(matches!(other.gauge().watch().await, Err(Error::Overloaded)));
    drop(client.measure().enqueue().unwrap());

    owner.disconnected();
    let (_other_session, other, mut peer) = attach(&mut owner);
    let (_, mut second) = for_signal("reopening", begin(&mut peer, 1, 1)).await;
    assert!(matches!(client.measure().enqueue(), Err(Error::Overloaded)));
    assert!(matches!(other.measure().enqueue(), Err(Error::Overloaded)));
    second.write(Frame::Page(vec![2]), LIMIT).await.unwrap();
    assert!(matches!(watch.next().await, Ok(Update::Replace(2))));
    assert!(matches!(other.gauge().watch().await, Err(Error::Overloaded)));
    drop(other.measure().enqueue().unwrap());
}
