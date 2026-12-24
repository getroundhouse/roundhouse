use std::task::{Context as PollContext, Waker};
use std::time::Duration;

use print_shop::PrintShop;
use rrpc::{Context, HandlerResult, Side};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Connection, Duplex, Limits, ServerDrain};
use tokio::sync::{mpsc, oneshot};

use super::duplex::pipes;
use super::transport::connected;
use super::{endpoint, peers};

// Comfortably longer than waiting::LIMIT so ordinary RPC expiry cannot satisfy cancellation waits.
const RPC_LIMIT: Duration = Duration::from_secs(30);

#[rrpc::service]
trait Work {
    #[rpc(timeout = RPC_LIMIT)]
    fn search(id: u64) -> Query<u64>;

    #[rpc(timeout = RPC_LIMIT)]
    fn record(id: u64) -> Command<u64>;
}

#[rrpc::protocol(profile = PrintShop, caller = Side::Initiator)]
trait ToWork: Work {}

struct Gate(mpsc::Sender<(u64, oneshot::Sender<()>)>);

impl Work for Gate {
    async fn search(&self, cx: Context, id: u64) -> HandlerResult<u64> {
        self.record(cx, id).await
    }

    async fn record(&self, cx: Context, id: u64) -> HandlerResult<u64> {
        let (release, gate) = oneshot::channel();
        self.0.send((id, release)).await.unwrap();
        gate.await.unwrap();
        cx.reply(id)
    }
}

async fn check_cancellation_and_drain(a: impl Duplex, b: impl Duplex) {
    let limits = Limits { calls: 1, ..Limits::default() };
    let (tx, mut seen) = mpsc::channel(4);
    let incoming = ServerDrain::default();
    let server = Connection::<PrintShop>::builder(b)
        .with_limits(limits)
        .with_server_drain(incoming.clone())
        .serve(ToWork::server(Gate(tx)))
        .start()
        .unwrap();
    let conn = Connection::<PrintShop>::builder(a).with_limits(limits).start().unwrap();
    let session = connected(ToWork::spec(), conn.channel()).unwrap();
    let client = WorkClient::new(session.client());

    // Dropping an active query closes the stream, cancels the server handler and frees capacity.
    let query = client.search(1).enqueue().unwrap();
    let (id, mut query_release) = waiting::task::for_signal("query handler to start", seen.recv()).await.unwrap();
    assert_eq!(id, 1);
    assert_eq!(client.record(2).enqueue().err(), Some(rrpc::Error::Overloaded));
    drop(query);
    waiting::task::for_signal("query handler to cancel", query_release.closed()).await;

    let reply = client.record(2).enqueue().unwrap();
    let (id, cmd_release) = waiting::task::for_signal("command handler to start", seen.recv()).await.unwrap();
    assert_eq!(id, 2);
    drop(reply);
    let mut drain = std::pin::pin!(conn.drain_commands());
    assert!(drain.as_mut().poll(&mut PollContext::from_waker(Waker::noop())).is_pending());
    cmd_release.send(()).unwrap();
    waiting::task::for_signal("command drain to finish", &mut drain).await;

    // Verify the single slot is usable again.
    let follow = client.record(3).enqueue().unwrap();
    let (id, release) = waiting::task::for_signal("follow-up handler to start", seen.recv()).await.unwrap();
    assert_eq!(id, 3);
    let mut shutdown = std::pin::pin!(incoming.begin_shutdown());
    let mut cx = PollContext::from_waker(Waker::noop());
    assert!(shutdown.as_mut().poll(&mut cx).is_pending());
    assert!(std::pin::pin!(server.drain_commands()).poll(&mut cx).is_ready());
    release.send(()).unwrap();
    assert_eq!(waiting::task::for_signal("follow-up reply", follow).await, Ok(3));
    waiting::task::for_signal("server drain", shutdown).await;
    assert_eq!(client.record(4).await, Err(rrpc::Error::Overloaded));
}

#[tokio::test]
async fn iroh_propagates_query_cancellation_and_drains_commands_with_dropped_replies() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    check_cancellation_and_drain(Iroh::new(a), Iroh::new(b)).await;
}

#[tokio::test]
async fn stdio_propagates_query_cancellation_and_drains_commands_with_dropped_replies() {
    let (a, b) = pipes::<PrintShop>().await;
    check_cancellation_and_drain(a, b).await;
}

#[tokio::test]
async fn a_started_command_finishes_after_its_connection_closes() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let (tx, mut seen) = mpsc::channel(1);
    let incoming = ServerDrain::default();
    let server = Connection::<PrintShop>::builder(Iroh::new(b))
        .with_server_drain(incoming.clone())
        .serve(ToWork::server(Gate(tx)))
        .start()
        .unwrap();
    let conn = Connection::<PrintShop>::builder(Iroh::new(a)).start().unwrap();
    let session = connected(ToWork::spec(), conn.channel()).unwrap();
    let reply = WorkClient::new(session.client()).record(1).enqueue().unwrap();
    let (_, release) = waiting::task::for_signal("command handler to start", seen.recv()).await.unwrap();

    conn.close(rrpc::Error::Disconnected);
    assert_eq!(reply.await, Err(rrpc::Error::Disconnected));
    waiting::task::for_signal("server to see the close", server.closed()).await;
    let mut finished = std::pin::pin!(incoming.begin_shutdown());
    assert!(finished.as_mut().poll(&mut PollContext::from_waker(Waker::noop())).is_pending());

    release.send(()).expect("the handler is still running");
    waiting::task::for_signal("command to finish", finished).await;
}
