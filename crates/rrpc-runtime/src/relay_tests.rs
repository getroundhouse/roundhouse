use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use rrpc::{AtRevision, Context, Domain, Error, HandlerResult};
use tokio::io::duplex;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, advance, timeout};

use crate::frame::Frame;
use crate::tests::{authenticate, channel, ready_session};
use crate::{Channel, Limits, Pipe, Server, Session};

const LIMIT: Duration = Duration::from_secs(3);
const A: u64 = 9;
const B: u64 = 8;

struct Screen;
impl Domain for Screen {
    type Key = u64;

    const NAME: &'static str = "screen";
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
enum Input {
    #[n(1)]
    Enter,
    #[n(2)]
    Paste,
}

#[rrpc::service]
trait Controls {
    #[rpc(timeout = LIMIT, ordering = Screen(id))]
    fn input(id: u64, key: Input) -> Command<()>;

    #[rpc(timeout = LIMIT, ordering = Screen(id))]
    fn fit(id: u64, width: u32) -> Command<AtRevision<u32>>;

    #[rpc(timeout = LIMIT, ordering = Screen(id))]
    fn close(id: u64) -> Command<()>;
}

#[rrpc::protocol]
trait ToRelay: Controls {}
#[rrpc::protocol]
trait ToDisplay: Controls {}

struct Relay(ControlsClient);

impl Controls for Relay {
    fn input(&self, cx: Context, id: u64, key: Input) -> impl Future<Output = HandlerResult<()>> {
        ready(cx.forward(self.0.input(id, key)))
    }

    fn fit(&self, cx: Context, id: u64, width: u32) -> impl Future<Output = HandlerResult<AtRevision<u32>>> {
        ready(match width {
            0 => cx.forward(self.0.fit(id + 1, width)),
            1 => {
                drop(cx.forward(self.0.fit(id, width)).unwrap());
                Err(Error::Unauthorized)
            }
            _ => cx.forward(self.0.fit(id, width)),
        })
    }

    fn close(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<()>> {
        ready(cx.forward(self.0.close(id)))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Input(Input),
    Fit(Instant),
    Close(Instant),
}

struct Display(mpsc::Sender<(u64, Action)>, Arc<Notify>);

impl Controls for Display {
    fn input(&self, cx: Context, id: u64, key: Input) -> impl Future<Output = HandlerResult<()>> {
        self.0.try_send((id, Action::Input(key))).unwrap();
        ready(cx.reply(()))
    }

    async fn fit(&self, cx: Context, id: u64, width: u32) -> HandlerResult<AtRevision<u32>> {
        self.0.try_send((id, Action::Fit(cx.deadline().into()))).unwrap();
        if id == A {
            self.1.notified().await;
        }
        cx.reply(AtRevision { value: width, revision: 42 })
    }

    fn close(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<()>> {
        self.0.try_send((id, Action::Close(cx.deadline().into()))).unwrap();
        ready(cx.reply(()))
    }
}

struct Hop(Server, mpsc::Receiver<Pipe>);

impl Hop {
    async fn accept(&mut self) -> Pipe {
        let mut pipe = self.1.recv().await.unwrap();
        let (bytes, writer) = duplex(4096);
        let output = pipe.send.replace(Box::new(writer)).unwrap();
        let server = self.0.clone();
        tokio::spawn(async move { server.serve(pipe).await.unwrap() });
        Pipe::new(output, bytes)
    }
}

// Withhold complete replies independently of request delivery and handler execution.
async fn release(pipe: &mut Pipe, count: usize) {
    let mut results = Vec::new();
    for _ in 0..count {
        results.push(pipe.read::<(u64, Frame)>(4096).await.unwrap());
    }
    results.sort_by_key(|r| r.0);
    for (index, reply) in results.into_iter().enumerate().rev() {
        assert_eq!(reply.0, index as u64);
        pipe.write(reply, 4096).await.unwrap();
    }
}

struct Rig {
    _upstream: Session,
    controls: ControlsClient,
    downstream: Session,
    pinned: Channel,
    relay: Hop,
    display: Hop,
    seen: mpsc::Receiver<(u64, Action)>,
    apply: Arc<Notify>,
}

fn rig(outer: usize, inner: usize) -> Rig {
    let (a, relay) = channel();
    let (b, display) = channel();
    let (tx, seen) = mpsc::channel(8);
    let apply = Arc::new(Notify::new());
    let front = Limits { calls: outer, ..Limits::default() };
    let back = Limits { calls: inner, ..Limits::default() };
    let upstream = ready_session(ToRelay::spec(), &Channel::new(a, front));
    let controls = ControlsClient::new(upstream.client());
    let mut downstream = Session::new(ToDisplay::spec());
    let pinned = authenticate(&mut downstream, b, back);
    let client = ControlsClient::new(downstream.client());
    let relay = Hop(Server::new(ToRelay::server(Relay(client)), front), relay);
    let display = Hop(Server::new(ToDisplay::server(Display(tx, apply.clone())), back), display);
    Rig { _upstream: upstream, controls, downstream, pinned, relay, display, seen, apply }
}

#[tokio::test(start_paused = true)]
async fn two_hops_preserve_submission_order_through_local_completion_while_replies_wait() {
    timeout(LIMIT, burst()).await.unwrap();
}

async fn burst() {
    let mut r = rig(5, 5);
    let c = &r.controls;
    let start = Instant::now();
    let cap = start + Duration::from_secs(2);
    let enter = c.input(A, Input::Enter).enqueue().unwrap();
    let fit = c.fit(A, 120).until(cap.into()).enqueue().unwrap();
    let paste = c.input(A, Input::Paste).enqueue().unwrap();
    let close = c.close(A).enqueue().unwrap();
    assert!(matches!(c.close(A).enqueue(), Err(Error::Overloaded)));

    let mut outer = r.relay.accept().await;
    let mut inner = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Enter))));
    assert_eq!(r.seen.recv().await, Some((A, Action::Fit(cap))));
    let other = c.fit(B, 90).enqueue().unwrap();
    let mut outer_b = r.relay.accept().await;
    let mut inner_b = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((B, Action::Fit(start + LIMIT))));
    release(&mut inner_b, 1).await;
    release(&mut outer_b, 1).await;
    assert_eq!(other.await, Ok(AtRevision { value: 90, revision: 42 }));
    assert!(r.seen.is_empty());

    advance(Duration::from_millis(500)).await;
    r.apply.notify_one();
    assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Paste))));
    assert_eq!(r.seen.recv().await, Some((A, Action::Close(start + LIMIT))));
    release(&mut inner, 4).await;
    release(&mut outer, 4).await;
    assert_eq!(close.await, Ok(()));
    assert_eq!(paste.await, Ok(()));
    assert_eq!(fit.await, Ok(AtRevision { value: 120, revision: 42 }));
    assert_eq!(enter.await, Ok(()));
}

#[tokio::test(start_paused = true)]
async fn a_request_in_transit_can_start_after_the_original_caller_times_out() {
    let mut r = rig(2, 2);
    let deadline = Instant::now() + LIMIT / 2;
    let enter = r.controls.input(A, Input::Enter).until(deadline.into()).enqueue().unwrap();

    // Leave the request in the first transport until the caller has stopped waiting.
    assert_eq!(enter.await, Err(Error::Timeout));
    assert_eq!(Instant::now(), deadline);
    assert!(r.seen.is_empty());
    advance(LIMIT).await;

    timeout(LIMIT, async {
        let _outer = r.relay.accept().await;
        let mut inner = r.display.accept().await;
        assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Enter))));
        release(&mut inner, 1).await;
    })
    .await
    .unwrap();
}

#[tokio::test(start_paused = true)]
async fn only_returned_instructions_for_the_same_key_can_start_work() {
    let mut r = rig(4, 4);

    let wrong = r.controls.fit(A, 0).enqueue().unwrap();
    let discarded = r.controls.fit(A, 1).enqueue().unwrap();
    let last = r.controls.close(A).enqueue().unwrap();
    let mut outer = r.relay.accept().await;
    let mut inner = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((A, Action::Close(Instant::now() + LIMIT))));
    release(&mut inner, 1).await;
    release(&mut outer, 3).await;
    assert_eq!(wrong.await, Err(Error::Conflict));
    assert_eq!(discarded.await, Err(Error::Unauthorized));
    assert_eq!(last.await, Ok(()));
    assert!(r.seen.is_empty() && r.display.1.is_empty());
}

#[tokio::test(start_paused = true)]
async fn dropping_a_handle_still_consumes_downstream_capacity_until_the_reply_drains() {
    let mut r = rig(3, 2);
    drop(r.controls.input(A, Input::Enter).enqueue().unwrap());
    let refused = r.controls.input(A, Input::Paste).enqueue().unwrap();
    let mut outer = r.relay.accept().await;
    let mut inner = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Enter))));
    assert!(matches!(r.controls.close(A).enqueue(), Err(Error::Overloaded)));
    let failure = outer.read::<(u64, Frame)>(4096).await.unwrap();
    assert!(matches!(failure, (1, Frame::Failed(Error::Overloaded))));
    outer.write(failure, 4096).await.unwrap();
    assert_eq!(refused.await, Err(Error::Overloaded));
    release(&mut inner, 1).await;
    release(&mut outer, 1).await;
    assert!(r.seen.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_overlapping_stream_for_the_same_key_waits_for_the_active_handler() {
    let limits = Limits::default();
    let (tx, mut seen) = mpsc::channel(2);
    let apply = Arc::new(Notify::new());
    let server = Server::new(ToDisplay::server(Display(tx, apply.clone())), limits);
    let (first, mut incoming) = channel();
    let first = ready_session(ToDisplay::spec(), &Channel::new(first, limits));
    let fit = ControlsClient::new(first.client()).fit(A, 100).enqueue().unwrap();
    let original = server.clone();
    let serving = tokio::spawn(async move { original.serve(incoming.recv().await.unwrap()).await });
    assert_eq!(seen.recv().await, Some((A, Action::Fit(Instant::now() + LIMIT))));

    // Send a second stream to the same receiver while the first still holds the turn.
    let (second, mut incoming) = channel();
    let second = ready_session(ToDisplay::spec(), &Channel::new(second, limits));
    let close = ControlsClient::new(second.client()).close(A).enqueue().unwrap();
    let deadline = Instant::now() + LIMIT;
    let other = tokio::spawn(async move { server.serve(incoming.recv().await.unwrap()).await });
    assert!(timeout(Duration::from_millis(500), seen.recv()).await.is_err());

    apply.notify_one();
    assert_eq!(seen.recv().await, Some((A, Action::Close(deadline))));
    assert_eq!(close.await, Ok(()));
    assert_eq!(fit.await, Ok(AtRevision { value: 100, revision: 42 }));
    serving.await.unwrap().unwrap();
    other.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn constructing_a_call_or_converting_it_to_a_future_reserves_no_place_or_budget() {
    let mut r = rig(2, 2);
    let lazy = r.controls.close(A).into_future();
    advance(2 * LIMIT).await;
    let input = r.controls.input(A, Input::Enter).enqueue().unwrap();
    let mut outer = r.relay.accept().await;
    let mut inner = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Enter))));
    assert_eq!(lazy.await, Err(Error::Overloaded));
    release(&mut inner, 1).await;
    release(&mut outer, 1).await;
    assert_eq!(input.await, Ok(()));
    assert!(r.seen.is_empty());
}

#[tokio::test(start_paused = true)]
async fn replacing_the_worker_after_enter_never_replays_it_or_admits_more_on_the_uncertain_key() {
    let mut r = rig(3, 3);
    let enter = r.controls.input(A, Input::Enter).enqueue().unwrap();
    let mut outer = r.relay.accept().await;
    let mut old = r.display.accept().await;
    assert_eq!(r.seen.recv().await, Some((A, Action::Input(Input::Enter))));
    let (_, frame) = old.read::<(u64, Frame)>(4096).await.unwrap();
    assert!(matches!(frame, Frame::Reply(_)));

    let (replacement, incoming) = channel();
    r.downstream.disconnected();
    r.pinned.end(Error::Disconnected);
    authenticate(&mut r.downstream, replacement, r.pinned.limits);
    release(&mut outer, 1).await;
    assert_eq!(enter.await, Err(Error::Disconnected));
    assert!(matches!(r.controls.close(A).enqueue(), Err(Error::Disconnected)));

    let mut fresh = Hop(r.display.0, incoming);
    let other = r.controls.fit(B, 90).enqueue().unwrap();
    let mut outer = r.relay.accept().await;
    let mut inner = fresh.accept().await;
    assert_eq!(r.seen.recv().await, Some((B, Action::Fit(Instant::now() + LIMIT))));
    release(&mut inner, 1).await;
    release(&mut outer, 1).await;
    assert_eq!(other.await, Ok(AtRevision { value: 90, revision: 42 }));
    assert!(fresh.1.is_empty() && r.seen.is_empty());
}
