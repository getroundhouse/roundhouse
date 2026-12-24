use std::sync::Arc;
use std::time::Duration;

use rrpc::{Context, Domain, Error, HandlerResult, Result, encode};
use tokio::io::{AsyncReadExt, duplex};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::frame::{Frame, Start};
use crate::tests::{channel, ready_session};
use crate::{Channel, Limits, Pipe, Server, Session};

const WAIT: Duration = Duration::from_secs(2);
const A: u64 = 9;
const B: u64 = 8;

struct Page;
impl Domain for Page {
    type Key = u64;

    const NAME: &'static str = "page";
}

#[rrpc::service]
trait Press {
    #[rpc(timeout = WAIT, ordering = Page(id))]
    fn print(id: u64, text: String) -> Command<String>;
}

#[rrpc::protocol]
trait ToPress: Press {}

struct Printer(Arc<Notify>, mpsc::Sender<String>);

impl Press for Printer {
    async fn print(&self, cx: Context, _: u64, text: String) -> HandlerResult<String> {
        self.1.try_send(text.clone()).unwrap();
        if text == "hold" {
            self.0.notified().await;
        }
        cx.reply(if text == "wide" { "x".repeat(256) } else { text })
    }
}

struct Rig {
    _session: Session,
    client: PressClient,
    peer: mpsc::Receiver<Pipe>,
    server: Server,
    gate: Arc<Notify>,
    seen: mpsc::Receiver<String>,
}

impl Rig {
    fn new(client_calls: usize, server_calls: usize) -> Self {
        let (sender, peer) = channel();
        let pinned = Channel::new(sender, Limits { calls: client_calls, ..Limits::default() });
        let session = ready_session(ToPress::spec(), &pinned);
        let client = PressClient::new(session.client());
        let gate = Arc::new(Notify::new());
        let (tx, seen) = mpsc::channel(16);
        let limits = Limits { calls: server_calls, frame_bytes: 128, ..Limits::default() };
        let server = Server::new(ToPress::server(Printer(gate.clone(), tx)), limits);
        Self { _session: session, client, peer, server, gate, seen }
    }

    async fn serve(&mut self) -> JoinHandle<Result<()>> {
        let pipe = waiting::task::for_signal("peer pipe", self.peer.recv()).await.unwrap();
        let server = self.server.clone();
        tokio::spawn(async move { server.serve(pipe).await })
    }

    async fn reuse(&mut self) {
        let fresh = self.client.print(A, "fresh".into()).enqueue().unwrap();
        let serving = self.serve().await;
        assert_eq!(fresh.await, Ok("fresh".into()));
        assert_eq!(self.seen.try_recv().as_deref(), Ok("fresh"));
        assert!(self.seen.is_empty());
        serving.await.unwrap().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn refusing_ticket_one_preserves_the_running_handler_and_its_reply() {
    let mut r = Rig::new(3, 2);
    let first = r.client.print(A, "hold".into()).enqueue().unwrap();
    let serving = r.serve().await;
    assert_eq!(r.seen.recv().await.as_deref(), Some("hold"));

    assert_eq!(r.client.print(A, "second".into()).await, Err(Error::Overloaded));
    assert!(r.seen.is_empty());
    r.gate.notify_one();
    assert_eq!(first.await, Ok("hold".into()));
    serving.await.unwrap().unwrap();
    r.reuse().await;
}

#[tokio::test(start_paused = true)]
async fn full_reply_queue_backpressures_refusals_without_holding_the_handler_turn() {
    let mut r = Rig::new(6, 3);
    let first = r.client.print(A, "hold".into()).enqueue().unwrap();
    let mut pipe = r.peer.recv().await.unwrap();
    let (bytes, writer) = duplex(1);
    let mut bridge = Pipe::new(pipe.send.replace(Box::new(writer)).unwrap(), bytes);
    let server = r.server.clone();
    let mut serving = tokio::spawn(async move { server.serve(pipe).await });
    assert_eq!(r.seen.recv().await.as_deref(), Some("hold"));

    // Exhaust global capacity with a free slot on A. One refusal blocks in the writer,
    // two fill the channel and the fourth has to wait for space.
    let busy = r.server.calls.try_acquire_many(2).unwrap();
    let refused = [(); 4].map(|()| r.client.print(A, "next".into()).enqueue().unwrap());
    assert!(timeout(WAIT / 8, &mut serving).await.is_err());
    r.gate.notify_one();
    assert!(timeout(WAIT / 8, &mut serving).await.is_err());
    let gate = r.server.gates.get(rrpc::order::<Page>(&A).unwrap(), r.server.limits);
    assert!(gate.lock.try_lock().is_ok());

    for _ in 0..5 {
        let reply: (u64, Frame) = bridge.read(128).await.unwrap();
        bridge.write(reply, 128).await.unwrap();
    }
    assert_eq!(first.await, Ok("hold".into()));
    for pending in refused {
        assert_eq!(pending.await, Err(Error::Overloaded));
    }
    assert!(r.seen.is_empty());
    serving.await.unwrap().unwrap();
    drop(busy);
    r.reuse().await;
}

#[tokio::test(start_paused = true)]
async fn an_initial_refusal_covers_the_whole_burst_even_if_the_request_writer_breaks_first() {
    for delayed in [false, true] {
        let mut r = Rig::new(4, 1);
        r.server.limits.frame_bytes = 16 * 1024;
        let held = r.client.print(B, "hold".into()).enqueue().unwrap();
        let serving = r.serve().await;
        assert_eq!(r.seen.recv().await.as_deref(), Some("hold"));

        // Fill the request pipe so closing its reader interrupts the first write.
        let text = if delayed { "x".repeat(8192) } else { "small".into() };
        let mut a = r.client.print(A, text).enqueue().unwrap();
        let b = r.client.print(A, "queued".into()).enqueue().unwrap();
        let mut pipe = r.peer.recv().await.unwrap();
        if delayed {
            let (bytes, writer) = duplex(128);
            let mut reply = Pipe::new(pipe.send.replace(Box::new(writer)).unwrap(), bytes);
            r.server.serve(pipe).await.unwrap();
            let frame: Frame = reply.read(128).await.unwrap();
            assert!(matches!(frame, Frame::Failed(Error::Overloaded)));
            assert!(timeout(WAIT / 4, &mut a).await.is_err());
            reply.write(frame, 128).await.unwrap();
        } else {
            r.server.serve(pipe).await.unwrap();
        }
        assert_eq!((a.await, b.await), (Err(Error::Overloaded), Err(Error::Overloaded)));
        assert!(r.seen.is_empty());
        r.gate.notify_one();
        assert_eq!(held.await, Ok("hold".into()));
        serving.await.unwrap().unwrap();
        r.reuse().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_disconnect_before_the_initial_refusal_leaves_the_write_uncertain() {
    let mut r = Rig::new(3, 0);
    let pending = r.client.print(A, "x".repeat(8192)).enqueue().unwrap();
    let mut pipe = r.peer.recv().await.unwrap();
    let send = pipe.send.replace(Box::new(tokio::io::sink())).unwrap();
    r.server.serve(pipe).await.unwrap();
    drop(send);
    assert_eq!(pending.await, Err(Error::Disconnected));
    assert!(matches!(r.client.print(A, "next".into()).enqueue(), Err(Error::Disconnected)));
}

#[tokio::test(start_paused = true)]
async fn an_oversized_result_keeps_its_ticket_and_allows_a_neighboring_reply() {
    let mut r = Rig::new(3, 3);
    let big = r.client.print(A, "wide".into()).enqueue().unwrap();
    let small = r.client.print(A, "small".into()).enqueue().unwrap();
    let serving = r.serve().await;
    assert_eq!(big.await, Err(Error::TooLarge));
    assert_eq!(small.await, Ok("small".into()));
    assert_eq!(r.seen.try_recv().as_deref(), Ok("wide"));
    assert_eq!(r.seen.try_recv().as_deref(), Ok("small"));
    serving.await.unwrap().unwrap();
    r.reuse().await;
}

#[tokio::test(start_paused = true)]
async fn bare_overload_after_a_numbered_reply_or_an_unknown_ticket_stops_the_key() {
    for late in [false, true] {
        let mut r = Rig::new(3, 3);
        let first = r.client.print(A, "one".into()).enqueue().unwrap();
        let second = r.client.print(A, "two".into()).enqueue().unwrap();
        let mut pipe = r.peer.recv().await.unwrap();
        let _: (u64, Start) = pipe.read(128).await.unwrap();
        let _: (u64, Start) = pipe.read(128).await.unwrap();
        let failure = Frame::Failed(Error::Overloaded);
        if late {
            pipe.write((0_u64, Frame::Reply(encode("one").unwrap())), 128).await.unwrap();
            assert_eq!(first.await, Ok("one".into()));
            pipe.write(failure, 128).await.unwrap();
        } else {
            pipe.write((5_u64, failure), 128).await.unwrap();
            assert_eq!(first.await, Err(Error::Malformed));
        }
        assert_eq!(second.await, Err(Error::Malformed));
        assert!(matches!(r.client.print(A, "next".into()).enqueue(), Err(Error::Disconnected)));
    }
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_ordered_reply_emits_no_fallback_and_fences_the_key() {
    let mut r = Rig::new(3, 3);
    r.server.limits.io_timeout = WAIT / 2;
    let first = r.client.print(A, "one".into()).enqueue().unwrap();
    let mut pipe = r.peer.recv().await.unwrap();
    let (mut bytes, writer) = duplex(5);
    let output = pipe.send.replace(Box::new(writer)).unwrap();
    assert_eq!(r.server.serve(pipe).await, Err(Error::Timeout));
    let mut partial = Vec::new();
    bytes.read_to_end(&mut partial).await.unwrap();
    assert_eq!(partial.len(), 5);
    drop(output);
    assert_eq!(first.await, Err(Error::Disconnected));
    assert!(matches!(r.client.print(A, "next".into()).enqueue(), Err(Error::Disconnected)));
}

/// Simulate the client adding a method, or extending a known method's arguments beyond what the server reads.
fn newer(client: &PressClient, unknown: bool) -> rrpc::Command<String> {
    let api = client.as_ref();
    let key = rrpc::order::<Page>(&A).unwrap();
    let mut request = api.request("Press.print", encode((A, 42_u64)).unwrap(), Some(key)).unwrap();
    if unknown {
        request.method.name = "Press.bind";
    }
    rrpc::Command::new(api.clone(), Ok(request))
}

#[tokio::test(start_paused = true)]
async fn a_partial_router_refuses_an_unserved_ordered_method_without_losing_the_burst() {
    let mut r = Rig::new(4, 4);
    r.server.router = Arc::new(rrpc::Router::new(ToPress::spec()));
    let replies = [(); 2].map(|()| r.client.print(A, "missing".into()).enqueue().unwrap());
    let serving = r.serve().await;
    for reply in replies {
        assert_eq!(reply.await, Err(Error::Unsupported));
    }
    serving.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_first_recognized_ordered_call_establishes_the_key() {
    let mut r = Rig::new(4, 4);
    let unknown = newer(&r.client, true).enqueue().unwrap();
    let unreadable = newer(&r.client, false).enqueue().unwrap();
    let known = r.client.print(A, "known".into()).enqueue().unwrap();
    let serving = r.serve().await;
    assert_eq!(unknown.await, Err(Error::Unsupported));
    assert_eq!(unreadable.await, Err(Error::Unsupported));
    assert_eq!(known.await, Ok("known".into()));
    assert_eq!(r.seen.try_recv().as_deref(), Ok("known"));
    assert!(r.seen.is_empty());
    serving.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_unsupported_middle_call_leaves_both_neighbors_running() {
    for unknown in [true, false] {
        let mut r = Rig::new(4, 4);
        let first = r.client.print(A, "hold".into()).enqueue().unwrap();
        let serving = r.serve().await;
        assert_eq!(r.seen.recv().await.as_deref(), Some("hold"));
        let middle = newer(&r.client, unknown).enqueue().unwrap();
        let last = r.client.print(A, "last".into()).enqueue().unwrap();
        assert_eq!(middle.await, Err(Error::Unsupported));
        assert!(r.seen.is_empty());
        r.gate.notify_one();
        assert_eq!(first.await, Ok("hold".into()));
        assert_eq!(last.await, Ok("last".into()));
        assert_eq!(r.seen.try_recv().as_deref(), Ok("last"));
        assert!(r.seen.is_empty());
        serving.await.unwrap().unwrap();
        r.reuse().await;
    }
}

#[tokio::test(start_paused = true)]
async fn gaps_conflicting_keys_and_invalid_envelopes_still_stop_a_burst() {
    #[derive(Debug)]
    enum Fault {
        Gap,
        Key,
        Direction,
        Watch,
        Minimum,
    }
    for fault in [Fault::Gap, Fault::Key, Fault::Direction, Fault::Watch, Fault::Minimum] {
        let mut r = Rig::new(4, 4);
        let _first = r.client.print(A, "hold".into()).enqueue().unwrap();
        let mut peer = r.peer.recv().await.unwrap();
        let (_, mut next): (u64, Start) = peer.read(128).await.unwrap();
        let (send, read) = duplex(128);
        let mut caller = Pipe::new(send, tokio::io::empty());
        let server = Pipe::new(tokio::io::sink(), read);
        let serving = tokio::spawn(async move { r.server.serve(server).await });
        caller.write((0_u64, &next), 128).await.unwrap();
        assert_eq!(r.seen.recv().await.as_deref(), Some("hold"));

        let mut ticket = 1_u64;
        let mut expected = Error::Malformed;
        next.name = "Press.bind".into();
        match fault {
            Fault::Key => {
                next.name = "Press.print".into();
                next.input = encode((B, "different key")).unwrap();
            }
            Fault::Gap => ticket = 2,
            Fault::Direction => {
                next.direction = "Wrong".into();
                expected = Error::Incompatible;
            }
            Fault::Watch => next.watching = true,
            Fault::Minimum => next.minimum = Some(1),
        }
        caller.write((ticket, next), 128).await.unwrap();
        assert_eq!(serving.await.unwrap(), Err(expected), "{fault:?}");
        assert!(r.seen.is_empty());
    }
}
