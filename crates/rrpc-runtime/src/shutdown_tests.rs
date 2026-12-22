use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use rrpc::{Error, Result, encode};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinHandle;
use tokio::time::{advance, timeout};
use waiting::task::for_signal;

use crate::frame::{Frame, Start};
use crate::ownership_tests::held_server;
use crate::tests::{LIMIT, channel};
use crate::{Limits, Pipe, Server, ServerDrain, Transport};

const CALL: Duration = Duration::from_secs(5);

fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

fn request(method: &str, input: impl minicbor::Encode<()>) -> Start {
    Start {
        direction: "ToCatalog".into(),
        name: format!("Catalog.{method}"),
        input: encode(input).unwrap(),
        minimum: None,
        watching: false,
        remaining: CALL,
        incremental: false,
    }
}

async fn pipes() -> (Pipe, Pipe) {
    let (link, mut peer) = channel();
    (link.open().await.unwrap(), peer.try_recv().unwrap())
}

/// Admits the request before returning.
fn begin(server: &Server, pipe: Pipe) -> JoinHandle<Result<()>> {
    let server = server.clone();
    let mut serving = Box::pin(async move { server.serve(pipe).await });
    assert!(poll(serving.as_mut()).is_pending());
    tokio::spawn(serving)
}

#[tokio::test(start_paused = true)]
async fn shutdown_waits_for_the_handler_then_for_the_caller_to_finish_reading() {
    let drain = ServerDrain::default();
    let (server, mut started) = held_server(Limits { calls: 1, ..Limits::default() });
    let server = server.with_server_drain(drain.clone());
    let (mut caller, incoming) = pipes().await;
    caller.write(request("stop", (1_u64,)), LIMIT).await.unwrap();
    let serving = begin(&server, incoming);
    let (1, release) = for_signal("the handler", started.recv()).await.unwrap() else { panic!() };

    let mut shutdown = pin!(drain.begin_shutdown());
    assert!(poll(shutdown.as_mut()).is_pending());
    release.send(()).unwrap();
    drop(for_signal("the call slot", server.calls.acquire()).await.unwrap());
    assert!(!serving.is_finished());
    assert!(poll(shutdown.as_mut()).is_pending());

    let frame = poll(pin!(caller.read::<Frame>(LIMIT)));
    assert!(matches!(frame, Poll::Ready(Ok(Frame::Reply(bytes))) if bytes == encode(1_u64).unwrap()));
    drop(caller);
    serving.await.unwrap().unwrap();
    assert!(poll(shutdown).is_ready());
}

#[tokio::test(start_paused = true)]
async fn a_second_clients_unread_rename_outlasts_stop_and_an_abandoned_wait() {
    let drain = ServerDrain::default();
    let editing = held_server(Limits::default()).0.with_server_drain(drain.clone());
    let (mut editor, edit) = pipes().await;
    editor.write(request("rename", (2_u64,)), LIMIT).await.unwrap();
    let rename = begin(&editing, edit);

    let (stopping, mut started) = held_server(Limits::default());
    let stopping = stopping.with_server_drain(drain.clone());
    let (mut caller, stop) = pipes().await;
    caller.write(request("stop", (1_u64,)), LIMIT).await.unwrap();
    let serving = begin(&stopping, stop);
    let (_, release) = for_signal("the Stop handler", started.recv()).await.unwrap();
    drop(drain.begin_shutdown());

    let (mut late, arrival) = pipes().await;
    late.write(request("rename", (3_u64,)), LIMIT).await.unwrap();
    editing.serve(arrival).await.unwrap();
    assert!(matches!(late.read::<Frame>(LIMIT).await, Ok(Frame::Failed(Error::Overloaded))));
    release.send(()).unwrap();
    assert!(matches!(caller.read::<Frame>(LIMIT).await, Ok(Frame::Reply(_))));
    drop(caller);
    serving.await.unwrap().unwrap();

    let mut shutdown = pin!(drain.begin_shutdown());
    assert!(poll(shutdown.as_mut()).is_pending());
    assert!(matches!(editor.read::<Frame>(LIMIT).await, Ok(Frame::Reply(_))));
    drop(editor);
    rename.await.unwrap().unwrap();
    assert!(poll(shutdown).is_ready());
}

#[tokio::test(start_paused = true)]
async fn a_command_queued_behind_a_query_keeps_its_reply_when_a_later_ticket_is_refused() {
    let drain = ServerDrain::default();
    let (server, mut started) = held_server(Limits { calls: 5, ..Limits::default() });
    let server = server.with_server_drain(drain.clone());
    let (mut caller, stream) = pipes().await;
    let call = |ticket: u64, method| (ticket, request(method, (7_u64, ticket)));
    caller.write(call(0, "read_desk"), LIMIT).await.unwrap();
    caller.write(call(1, "edit_desk"), LIMIT).await.unwrap();
    let mut serving = Box::pin(async move { server.serve(stream).await });
    assert!(poll(serving.as_mut()).is_pending());
    let (0, release) = started.try_recv().unwrap() else { panic!() };

    let mut shutdown = pin!(drain.begin_shutdown());
    assert!(poll(shutdown.as_mut()).is_pending());
    let task = tokio::spawn(serving);
    caller.write(call(2, "edit_desk"), LIMIT).await.unwrap();
    let refused: (u64, Frame) = for_signal("numbered refusal", caller.read(LIMIT)).await.unwrap();
    assert!(matches!(refused, (2, Frame::Failed(Error::Overloaded))));
    release.send(()).unwrap();

    let mut seen = Vec::new();
    for _ in 0..2 {
        let (ticket, frame): (u64, Frame) = for_signal("earlier reply", caller.read(LIMIT)).await.unwrap();
        assert!(matches!(frame, Frame::Reply(bytes) if bytes == encode(ticket).unwrap()));
        seen.push(ticket);
    }
    seen.sort_unstable();
    assert_eq!(seen, [0, 1]);
    assert!(poll(shutdown.as_mut()).is_pending());
    drop(caller);
    task.await.unwrap().unwrap();
    assert!(poll(shutdown).is_ready());
}

#[tokio::test(start_paused = true)]
async fn standalone_reads_watches_and_partial_requests_never_delay_shutdown() {
    let drain = ServerDrain::default();
    let (server, mut started) = held_server(Limits::default());
    let server = server.with_server_drain(drain.clone());
    let (mut reader, query) = pipes().await;
    reader.write(request("search", (1_u64,)), LIMIT).await.unwrap();
    let query = pin!(server.serve(query));
    assert!(poll(query).is_pending());
    let (_, _release) = started.try_recv().unwrap();
    let (mut ordered, burst) = pipes().await;
    ordered.write((0_u64, request("read_desk", (7_u64, 1_u64))), LIMIT).await.unwrap();
    let burst = pin!(server.serve(burst));
    assert!(poll(burst).is_pending());
    let (_, _ordered_release) = started.try_recv().unwrap();

    let (mut subscriber, watch) = pipes().await;
    subscriber.write(Start { watching: true, ..request("updates", ()) }, LIMIT).await.unwrap();
    let watch = pin!(server.serve(watch));
    assert!(poll(watch).is_pending());
    assert!(matches!(subscriber.read::<Frame>(LIMIT).await, Ok(Frame::Accepted { .. })));
    let (mut caller, partial) = pipes().await;
    caller.send.as_mut().unwrap().write_u8(0).await.unwrap();
    let partial = pin!(server.serve(partial));
    assert!(poll(partial).is_pending());

    assert!(poll(pin!(drain.begin_shutdown())).is_ready());
    let (mut late, arrival) = pipes().await;
    late.write(request("search", (2_u64,)), LIMIT).await.unwrap();
    server.serve(arrival).await.unwrap();
    assert!(matches!(late.read::<Frame>(LIMIT).await, Ok(Frame::Failed(Error::Overloaded))));
}

#[tokio::test(start_paused = true)]
async fn unread_failures_take_stream_capacity_until_disconnect_or_the_io_deadline() {
    let drain = ServerDrain::default();
    let (server, _) = held_server(Limits { calls: 1, ..Limits::default() });
    let server = server.with_server_drain(drain.clone());
    let mut peers = Vec::new();
    for _ in 0..2 {
        let (mut caller, stream) = pipes().await;
        caller.write(request("rename", (0_u64,)), LIMIT).await.unwrap();
        let serving = begin(&server, stream);
        drop(for_signal("the call slot", server.calls.acquire()).await.unwrap());
        peers.push((caller, serving));
    }
    let (mut late, arrival) = pipes().await;
    late.write(request("rename", (3_u64,)), LIMIT).await.unwrap();
    server.serve(arrival).await.unwrap();
    assert!(matches!(late.read::<Frame>(LIMIT).await, Ok(Frame::Failed(Error::Overloaded))));

    let mut shutdown = pin!(drain.begin_shutdown());
    let (caller, serving) = peers.pop().unwrap();
    drop(caller);
    serving.await.unwrap().unwrap();
    assert_eq!(server.streams.available_permits(), 1);
    assert!(poll(shutdown.as_mut()).is_pending());
    let (mut caller, serving) = peers.pop().unwrap();
    assert!(matches!(caller.read::<Frame>(LIMIT).await, Ok(Frame::Failed(Error::Conflict))));
    assert!(!serving.is_finished());
    advance(server.limits.io_timeout).await;
    serving.await.unwrap().unwrap();
    assert!(poll(shutdown).is_ready());
}

#[tokio::test(start_paused = true)]
async fn a_started_command_finishes_without_its_caller_and_keeps_its_slot_and_shutdown_waiting() {
    for (ordered, disconnect) in [(false, false), (false, true), (true, false), (true, true)] {
        let drain = ServerDrain::default();
        let (server, mut started) = held_server(Limits { calls: 1, ..Limits::default() });
        let server = server.with_server_drain(drain.clone());
        let (mut caller, stream) = pipes().await;
        if ordered {
            caller.write((0_u64, request("clear_desk", (7_u64, 1_u64))), LIMIT).await.unwrap();
        } else {
            caller.write(request("stop", (1_u64,)), LIMIT).await.unwrap();
        }
        let serving = begin(&server, stream);
        let (_, release) = for_signal("the handler", started.recv()).await.unwrap();

        if disconnect {
            serving.abort();
        } else {
            advance(CALL).await;
        }
        drop(caller);
        let _ = serving.await;
        assert_eq!(server.calls.available_permits(), 0);
        let mut shutdown = pin!(drain.begin_shutdown());
        assert!(timeout(CALL, shutdown.as_mut()).await.is_err());

        release.send(()).expect("the handler is still running");
        for_signal("shutdown", shutdown).await;
        assert_eq!(server.calls.available_permits(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_timed_out_command_keeps_its_turn_and_one_that_expires_behind_it_never_starts() {
    let (server, mut started) = held_server(Limits::default());
    let mut releases = Vec::new();
    let mut callers = Vec::new();
    for id in [1_u64, 2, 3] {
        let (mut caller, stream) = pipes().await;
        caller.write((0_u64, request("clear_desk", (7_u64, id))), LIMIT).await.unwrap();
        let serving = begin(&server, stream);
        if id == 1 {
            releases.push(for_signal("the first handler", started.recv()).await.unwrap().1);
        }
        if id < 3 {
            // The paused clock moves to the deadline only once nothing else can run.
            assert_eq!(serving.await.unwrap(), Err(Error::Timeout));
        }
        callers.push(caller);
    }
    assert!(started.is_empty());

    releases.pop().unwrap().send(()).expect("the handler is still running");
    let (id, release) = for_signal("the third handler", started.recv()).await.unwrap();
    assert_eq!(id, 3);
    release.send(()).unwrap();
    let reply: (u64, Frame) = for_signal("the third reply", callers[2].read(LIMIT)).await.unwrap();
    assert!(matches!(reply, (0, Frame::Reply(_))));
}

#[tokio::test(start_paused = true)]
async fn a_command_never_starts_if_its_caller_gave_up_before_its_handler_first_ran() {
    let (server, mut started) = held_server(Limits::default());
    let (mut caller, stream) = pipes().await;
    caller.write(request("stop", (1_u64,)), LIMIT).await.unwrap();
    let serving = begin(&server, stream);

    advance(CALL).await;

    assert!(matches!(caller.read::<Frame>(LIMIT).await, Ok(Frame::Failed(Error::Timeout))));
    serving.await.unwrap().unwrap();
    drop(server);
    assert!(started.recv().await.is_none());
}
