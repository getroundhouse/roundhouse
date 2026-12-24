use std::future::IntoFuture;
use std::task::{Context as PollContext, Waker};
use std::time::Duration;

use rrpc::{Command, CommandReply, Context, Domain, Error, HandlerResult, PendingQuery, Query, encode};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{advance, timeout};

use crate::frame::{Frame, Start};
use crate::tests::{baseline, channel, ready_session};
use crate::{Channel, Limits, Pipe, Server, Session};

const LIMIT: Duration = Duration::from_secs(5);
const SHORT: Duration = Duration::from_millis(200);

struct Desk;
impl Domain for Desk {
    type Key = u64;

    const NAME: &'static str = "desk";
}

#[rrpc::service]
trait Catalog {
    #[rpc(timeout = LIMIT)]
    fn search(id: u64) -> Query<u64>;

    #[rpc(timeout = LIMIT)]
    fn rename(id: u64) -> Command<u64>;

    #[rpc(timeout = LIMIT)]
    fn stop(id: u64) -> Command<u64>;

    #[rpc(timeout = LIMIT, ordering = Desk(desk))]
    fn read_desk(desk: u64, id: u64) -> Query<u64>;

    #[rpc(timeout = LIMIT, ordering = Desk(desk))]
    fn edit_desk(desk: u64, id: u64) -> Command<u64>;

    #[rpc(timeout = LIMIT, ordering = Desk(desk))]
    fn clear_desk(desk: u64, id: u64) -> Command<u64>;

    #[subscription]
    fn updates() -> State<u64, u64>;
}

#[rrpc::protocol(subscription_open_timeout = LIMIT, subscription_read_timeout = LIMIT)]
trait ToCatalog: Catalog {}

struct Held(mpsc::Sender<(u64, oneshot::Sender<()>)>);

impl Catalog for Held {
    async fn search(&self, cx: Context, id: u64) -> HandlerResult<u64> {
        let (release, gate) = oneshot::channel();
        self.0.send((id, release)).await.unwrap();
        gate.await.unwrap();
        cx.reply(id)
    }

    fn stop(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        self.search(cx, id)
    }

    fn rename(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        std::future::ready(if id == 0 { Err(Error::Conflict) } else { cx.reply(id) })
    }

    fn read_desk(&self, cx: Context, _: u64, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        self.search(cx, id)
    }

    fn edit_desk(&self, cx: Context, _: u64, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        std::future::ready(cx.reply(id))
    }

    fn clear_desk(&self, cx: Context, _: u64, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        self.search(cx, id)
    }

    fn updates(&self, _: Context) -> impl Future<Output = rrpc::Result<rrpc::Feed<u64, u64>>> {
        std::future::ready(Ok(rrpc::Feed::new(0, 0)))
    }
}

pub(super) fn held_server(limits: Limits) -> (Server, mpsc::Receiver<(u64, oneshot::Sender<()>)>) {
    let (started, seen) = mpsc::channel(2);
    (Server::new(ToCatalog::server(Held(started)), limits), seen)
}

fn catalog(calls: usize) -> (Session, Channel, CatalogClient, mpsc::Receiver<Pipe>) {
    let (transport, peer) = channel();
    let pinned = Channel::new(transport, Limits { calls, ..Limits::default() });
    let session = ready_session(ToCatalog::spec(), &pinned);
    let client = CatalogClient::new(session.client());
    (session, pinned, client, peer)
}

#[tokio::test(start_paused = true)]
async fn generated_calls_keep_query_and_command_types_and_reject_mismatched_kinds() {
    let (session, pinned, client, peer) = catalog(2);
    let api = session.client();
    let query_req = api.request("Catalog.search", encode((1_u64,)).unwrap(), None);
    let command_req = api.request("Catalog.rename", encode((2_u64,)).unwrap(), None);
    assert_eq!(Command::<u64>::new(api.clone(), query_req).enqueue().err(), Some(Error::Unsupported));
    assert_eq!(Query::<u64>::new(api, command_req).enqueue().err(), Some(Error::Unsupported));
    assert!(peer.is_empty());
    assert_eq!(pinned.calls.available_permits(), 2);

    let query: Query<u64> = client.search(1);
    let command: Command<u64> = client.rename(2);
    let _pending: PendingQuery<u64> = query.enqueue().unwrap();
    let _reply: CommandReply<u64> = command.enqueue().unwrap();
}

fn start(query: Query<u64>, enqueue: bool) -> rrpc::Task<'static, u64> {
    if enqueue {
        return Box::pin(query.enqueue().unwrap());
    }
    let mut future = query.into_future();
    assert!(future.as_mut().poll(&mut PollContext::from_waker(Waker::noop())).is_pending());
    future
}

#[tokio::test(start_paused = true)]
async fn dropping_a_query_frees_the_slot_immediately_and_stops_the_handler_if_started() {
    for enqueue in [true, false] {
        let (session, pinned, client, arrivals) = catalog(1);
        let (server, mut seen) = held_server(pinned.limits);
        let serving = tokio::spawn(server.serve_pipes(arrivals));

        // No yield yet. The first two searches must never reach the handler.
        drop(client.search(1));
        drop(start(client.search(2), enqueue));
        assert_eq!(pinned.calls.available_permits(), 1);

        let search = start(client.search(3), enqueue);
        let (id, mut held) = timeout(SHORT, seen.recv()).await.unwrap().unwrap();
        assert_eq!(id, 3);
        assert!(matches!(client.rename(4).enqueue(), Err(Error::Overloaded)));
        drop(search);
        assert_eq!(pinned.calls.available_permits(), 1);
        timeout(SHORT, held.closed()).await.unwrap();
        assert_eq!(timeout(SHORT, client.rename(4)).await.unwrap(), Ok(4));
        assert!(seen.try_recv().is_err());
        drop((client, session, pinned));
        serving.await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn a_view_reuses_its_only_slot_before_the_executor_can_poll_the_replacement() {
    let (session, pinned, client, arrivals) = catalog(1);
    let (server, mut seen) = held_server(Limits::default());
    let serving = tokio::spawn(server.serve_pipes(arrivals));
    // Keep the jobs as an executor could while the view replaces each search.
    let mut jobs = Vec::new();
    let mut task = None;
    let mut replace = |id| {
        let (delivery, retired) = oneshot::channel::<()>();
        client.search(id).replace(&mut task, |job| {
            jobs.push(job);
            delivery
        });
        retired
    };
    let mut first = replace(1);
    assert_eq!(pinned.calls.available_permits(), 0);
    let mut second = replace(2);
    assert_eq!(first.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    let (id, mut held) = timeout(SHORT, seen.recv()).await.unwrap().unwrap();
    assert_eq!(id, 2);
    assert_eq!(pinned.calls.available_permits(), 0);

    let _latest = replace(3);
    assert_eq!(second.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    let (id, answer) = timeout(SHORT, seen.recv()).await.unwrap().unwrap();
    assert_eq!(id, 3);
    answer.send(()).unwrap();
    timeout(SHORT, held.closed()).await.unwrap();
    assert_eq!(jobs.pop().unwrap().await, Ok(3));
    for earlier in jobs {
        assert_eq!(earlier.await, Err(Error::Disconnected));
    }
    drop((client, session, pinned));
    serving.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn dropped_ordered_query_keeps_sent_reply_accounting_and_skips_only_unsent_queries() {
    // Already sent on a shared ordered stream: keep consuming the reply and holding capacity.
    let (_session, pinned, client, mut peer) = catalog(3);
    let dropped_query = client.read_desk(7, 1).enqueue().unwrap();
    let sibling = client.edit_desk(7, 2).enqueue().unwrap();
    let mut pipe = timeout(SHORT, peer.recv()).await.unwrap().unwrap();
    let (first_ticket, _): (u64, Start) = pipe.read(4096).await.unwrap();
    let (second_ticket, _): (u64, Start) = pipe.read(4096).await.unwrap();
    assert_eq!((first_ticket, second_ticket), (0, 1));

    drop(dropped_query);
    assert_eq!(pinned.calls.available_permits(), 1);
    pipe.write((second_ticket, Frame::Reply(encode(2_u64).unwrap())), 4096).await.unwrap();
    assert_eq!(sibling.await, Ok(2));
    assert_eq!(pinned.calls.available_permits(), 2);
    pipe.write((first_ticket, Frame::Reply(encode(1_u64).unwrap())), 4096).await.unwrap();
    let _all = timeout(SHORT, pinned.calls.acquire_many(3)).await.unwrap().unwrap();

    // Drop before yielding to the driver. The skipped request must take no wire ticket.
    let (_session, pinned, client, mut peer) = catalog(3);
    let unsent = client.read_desk(7, 1).enqueue().unwrap();
    let next = client.edit_desk(7, 2).enqueue().unwrap();
    drop(unsent);
    let mut pipe = timeout(SHORT, peer.recv()).await.unwrap().unwrap();
    let (ticket, start): (u64, Start) = pipe.read(4096).await.unwrap();
    assert_eq!((ticket, start.name.as_str()), (0, "Catalog.edit_desk"));
    pipe.write((ticket, Frame::Reply(encode(2_u64).unwrap())), 4096).await.unwrap();
    assert_eq!(next.await, Ok(2));
    let _all = timeout(SHORT, pinned.calls.acquire_many(3)).await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn drain_cutoff_handles_out_of_order_completion_and_excludes_later_calls_queries_and_watches() {
    let (_session, pinned, client, mut peer) = catalog(8);
    timeout(SHORT, pinned.drain_commands()).await.unwrap();

    drop(client.rename(1).enqueue().unwrap());
    let mut pipe_slow = peer.recv().await.unwrap();
    let fast = client.rename(2).enqueue().unwrap();
    let mut pipe_fast = peer.recv().await.unwrap();
    let ordered = client.edit_desk(7, 3).enqueue().unwrap();
    let mut pipe_ord = peer.recv().await.unwrap();

    let drain_first = pinned.drain_commands();
    let later = client.rename(4).enqueue().unwrap();
    let mut pipe_later = peer.recv().await.unwrap();
    let query = client.search(5).enqueue().unwrap();
    let mut pipe_query = peer.recv().await.unwrap();
    let (watch, _stream) = tokio::join!(client.updates().watch(), baseline(&mut peer, 0));
    let _watch = watch.unwrap();

    let drain_second = pinned.drain_commands();
    let mut first = std::pin::pin!(drain_first);
    let mut second = std::pin::pin!(drain_second);
    assert!(timeout(SHORT, &mut first).await.is_err());

    let _: Start = pipe_fast.read(4096).await.unwrap();
    pipe_fast.write(Frame::Reply(encode(2_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(fast.await, Ok(2));
    assert!(timeout(SHORT, &mut first).await.is_err());

    // Leave only the ordered command pending before the cutoff, with later work still active.
    let _: Start = pipe_slow.read(4096).await.unwrap();
    pipe_slow.write(Frame::Reply(encode(1_u64).unwrap()), 4096).await.unwrap();
    assert!(timeout(SHORT, &mut first).await.is_err());

    let (ticket, _): (u64, Start) = pipe_ord.read(4096).await.unwrap();
    pipe_ord.write((ticket, Frame::Reply(encode(3_u64).unwrap())), 4096).await.unwrap();
    assert_eq!(ordered.await, Ok(3));
    timeout(SHORT, &mut first).await.unwrap();
    assert!(timeout(SHORT, &mut second).await.is_err());

    let _: Start = pipe_later.read(4096).await.unwrap();
    pipe_later.write(Frame::Reply(encode(4_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(later.await, Ok(4));
    timeout(SHORT, &mut second).await.unwrap();

    let _: Start = pipe_query.read(4096).await.unwrap();
    drop(query);
}

#[tokio::test(start_paused = true)]
async fn abandoning_drain_never_cancels_commands_and_terminal_errors_finish_the_drain() {
    let (_session, pinned, client, mut peer) = catalog(4);
    drop(client.rename(1).enqueue().unwrap());
    let mut pipe = peer.recv().await.unwrap();

    let abandoned = pinned.drain_commands();
    assert!(timeout(SHORT, abandoned).await.is_err());
    // A later drain includes that older command even if the newer batch finishes first.
    let newer = client.rename(2).enqueue().unwrap();
    let mut second = peer.recv().await.unwrap();
    let mut still_waiting = std::pin::pin!(pinned.drain_commands());
    let _: Start = second.read(4096).await.unwrap();
    second.write(Frame::Reply(encode(2_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(newer.await, Ok(2));
    assert!(timeout(SHORT, &mut still_waiting).await.is_err());
    let _: Start = pipe.read(4096).await.unwrap();
    pipe.write(Frame::Failed(Error::Internal), 4096).await.unwrap();
    timeout(SHORT, still_waiting).await.unwrap();

    let timed_out = client.rename(3).enqueue().unwrap();
    let _silent = peer.recv().await.unwrap();
    let drain = pinned.drain_commands();
    advance(LIMIT).await;
    timeout(SHORT, drain).await.unwrap();
    assert_eq!(timed_out.await, Err(Error::Timeout));
}

#[tokio::test(start_paused = true)]
async fn ending_a_channel_detaches_ordered_calls_but_keeps_independent_commands_on_the_original_transport() {
    let (_session, pinned, client, mut old_peer) = catalog(4);
    let independent = client.rename(1).enqueue().unwrap();
    let mut old_independent = old_peer.recv().await.unwrap();
    let ordered = client.edit_desk(7, 2).enqueue().unwrap();
    let _old_ordered = old_peer.recv().await.unwrap();

    let mut drain = std::pin::pin!(pinned.drain_commands());
    pinned.end(Error::Disconnected);

    assert_eq!(timeout(SHORT, ordered).await.unwrap(), Err(Error::Disconnected));
    assert!(timeout(SHORT, &mut drain).await.is_err());
    let _: Start = old_independent.read(4096).await.unwrap();
    old_independent.write(Frame::Reply(encode(1_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(timeout(SHORT, independent).await.unwrap(), Ok(1));
    timeout(SHORT, &mut drain).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn drain_commands_except_skips_excluded_commands_without_weakening_drain_commands() {
    let (_session, pinned, client, mut peer) = catalog(8);
    let activity = client.edit_desk(7, 1).enqueue().unwrap();
    let mut pipe_activity = peer.recv().await.unwrap();
    let first_edit = client.rename(2).enqueue().unwrap();
    let mut pipe_first = peer.recv().await.unwrap();

    let mut filtered = std::pin::pin!(pinned.drain_commands_except(&["Catalog.edit_desk"]));
    assert!(timeout(SHORT, &mut filtered).await.is_err());

    let second_edit = client.rename(3).enqueue().unwrap();
    let mut pipe_second = peer.recv().await.unwrap();
    let mut second_filtered = std::pin::pin!(pinned.drain_commands_except(&["Catalog.edit_desk"]));

    let _: Start = pipe_first.read(4096).await.unwrap();
    pipe_first.write(Frame::Reply(encode(2_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(first_edit.await, Ok(2));
    timeout(SHORT, &mut filtered).await.unwrap();
    assert!(timeout(SHORT, &mut second_filtered).await.is_err());

    let _: Start = pipe_second.read(4096).await.unwrap();
    pipe_second.write(Frame::Reply(encode(3_u64).unwrap()), 4096).await.unwrap();
    assert_eq!(second_edit.await, Ok(3));
    timeout(SHORT, &mut second_filtered).await.unwrap();
    // Excluded work alone completes the filtered drain immediately, while drain_commands still waits for it.
    timeout(SHORT, pinned.drain_commands_except(&["Catalog.edit_desk"])).await.unwrap();
    let mut general = std::pin::pin!(pinned.drain_commands());
    assert!(timeout(SHORT, &mut general).await.is_err());

    let (ticket, _): (u64, Start) = pipe_activity.read(4096).await.unwrap();
    pipe_activity.write((ticket, Frame::Reply(encode(1_u64).unwrap())), 4096).await.unwrap();
    assert_eq!(activity.await, Ok(1));
    timeout(SHORT, &mut general).await.unwrap();
}
