//! A consumer acts on processed events only after `ProcessedWatch::caught_up()`.

use rrpc::{Cursor, Error, Event, History, ProcessedWatch, ProcessingError, Result, Task, encode};
use tokio::sync::{mpsc, oneshot};
use waiting::task::for_signal;

use crate::frame::Frame;
use crate::replay_tests::{RunsClient, RunsService, Worker, client, connect, publish};
use crate::tests::{LIMIT, authenticate, begin, channel};
use crate::{Limits, Pipe, Publishers, Session};

/// Holds each event in its handler until the test decides how the write ends.
struct Writes(mpsc::Receiver<(u64, oneshot::Sender<Result<()>>)>);

fn held() -> (impl Fn(Event<String, u64>) -> Task<'static, ()> + Send + Sync + 'static, Writes) {
    let (entered, writes) = mpsc::channel(1);
    let handler = move |event: Event<String, u64>| -> Task<'static, ()> {
        let (finish, finished) = oneshot::channel();
        entered.try_send((event.position, finish)).unwrap();
        Box::pin(async move { finished.await.map_err(|_| Error::Internal)? })
    };
    (handler, Writes(writes))
}

impl Writes {
    async fn started(&mut self, position: u64) -> oneshot::Sender<Result<()>> {
        let (entered, finish) = for_signal("a handler to start", self.0.recv()).await.unwrap();
        assert_eq!(entered, position);
        finish
    }
}

async fn progress(watch: &mut ProcessedWatch) -> std::result::Result<u64, ProcessingError> {
    for_signal("progress", watch.next()).await.map(|cursor| cursor.through)
}

#[tokio::test(start_paused = true)]
async fn a_watch_at_its_tail_is_caught_up_on_open_and_on_reconnect_without_another_event() {
    for saved in [false, true] {
        let rpc = Publishers::new(LIMIT, Limits::default());
        let (mut session, api) = client(&rpc);
        let mut read = api.events(1);
        if saved {
            read = read.after(publish(&rpc, 1));
        }
        let mut watch = read.process_with(|_| async { panic!("nothing is left to process") }).watch().await.unwrap();
        assert!(watch.caught_up());

        session.disconnected();
        assert!(!watch.caught_up());
        authenticate(&mut session, connect(&rpc), Limits::default());
        assert!(!watch.caught_up());

        assert_eq!(progress(&mut watch).await, Ok(u64::from(saved)));
        assert!(watch.caught_up());
        session.end(Error::Unauthorized);
        assert!(!watch.caught_up());
    }
}

#[tokio::test(start_paused = true)]
async fn catch_up_waits_for_the_commit_at_the_opening_tail_and_never_for_later_events() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    let saved = publish(&rpc, 1);
    publish(&rpc, 1);
    publish(&rpc, 1);
    let (_session, api) = client(&rpc);
    let (handler, mut writes) = held();
    let mut watch = api.events(1).after(saved).process_with(handler).watch().await.unwrap();

    let second = writes.started(2).await;
    assert!(watch.ready() && !watch.caught_up());
    publish(&rpc, 1);
    second.send(Ok(())).unwrap();
    assert_eq!(progress(&mut watch).await, Ok(2));
    let third = writes.started(3).await;
    assert!(watch.ready() && !watch.caught_up());

    third.send(Ok(())).unwrap();
    assert_eq!(progress(&mut watch).await, Ok(3));
    assert!(watch.caught_up());
    let fourth = writes.started(4).await;
    assert!(watch.caught_up());
    fourth.send(Ok(())).unwrap();
    assert_eq!(progress(&mut watch).await, Ok(4));
    assert!(watch.caught_up());
}

#[tokio::test(start_paused = true)]
async fn a_failed_write_is_never_caught_up_and_a_fresh_watch_resumes_from_the_last_commit() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    let first = publish(&rpc, 1);
    let (_session, api) = client(&rpc);
    let (handler, mut writes) = held();
    let mut watch = api.events(1).process_with(handler).watch().await.unwrap();
    let cause = Error::Unavailable;
    writes.started(1).await.send(Err(cause)).unwrap();
    assert_eq!(progress(&mut watch).await, Err(ProcessingError::Handler { cursor: first, cause }));
    assert!(!watch.caught_up());

    let (handler, mut writes) = held();
    let mut watch = api.events(1).process_with(handler).watch().await.unwrap();
    writes.started(1).await.send(Ok(())).unwrap();
    assert_eq!(progress(&mut watch).await, Ok(1));
    assert!(watch.caught_up());

    let second = publish(&rpc, 1);
    writes.started(2).await.send(Err(cause)).unwrap();
    assert_eq!(progress(&mut watch).await, Err(ProcessingError::Handler { cursor: second, cause }));
    assert!(!watch.caught_up());
}

#[tokio::test(start_paused = true)]
async fn a_handler_that_panics_after_catch_up_clears_it() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    let (_session, api) = client(&rpc);
    let mut watch = api.events(1).process_with(|_| async { panic!("the write panicked") }).watch().await.unwrap();
    assert!(watch.caught_up());

    publish(&rpc, 1);
    assert_eq!(progress(&mut watch).await, Err(ProcessingError::Exchange(Error::Disconnected)));
    assert!(!watch.caught_up());
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_outlives_its_connection_counts_toward_the_replacements_tail() {
    for published_offline in [false, true] {
        let rpc = Publishers::new(LIMIT, Limits::default());
        publish(&rpc, 1);
        let (mut session, api) = client(&rpc);
        let (handler, mut writes) = held();
        let mut watch = api.events(1).process_with(handler).watch().await.unwrap();
        let first = writes.started(1).await;

        session.disconnected();
        if published_offline {
            publish(&rpc, 1);
        }
        authenticate(&mut session, connect(&rpc), Limits::default());
        first.send(Ok(())).unwrap();
        assert_eq!(progress(&mut watch).await, Ok(1));
        if published_offline {
            let second = writes.started(2).await;
            assert!(watch.ready() && !watch.caught_up());
            second.send(Ok(())).unwrap();
            assert_eq!(progress(&mut watch).await, Ok(2));
        }
        assert!(watch.caught_up());
        for_signal("every acknowledgement", rpc.flush()).await.unwrap();
        assert!(writes.0.is_empty());
    }
}

/// Serves one open by hand, so the test can fail the stream without touching the connection.
async fn serve(peer: &mut mpsc::Receiver<Pipe>, after: Cursor, tail: u64) -> Pipe {
    let page = encode(History::<String, u64> { after, events: vec![] }).unwrap();
    let (request, mut pipe) = for_signal("an open", begin(peer, tail, page.len() as u64)).await;
    assert_eq!(request.minimum, Some(after.through));
    pipe.write(Frame::Page(page), LIMIT).await.unwrap();
    assert_eq!(for_signal("the starting cursor", pipe.read::<Cursor>(LIMIT)).await.unwrap(), after);
    pipe
}

#[tokio::test(start_paused = true)]
async fn a_stream_reopening_on_a_current_connection_is_not_caught_up_until_its_new_tail() {
    for tail in [1, 2] {
        let first = publish(&Publishers::new(LIMIT, Limits::default()), 1);
        let (transport, mut peer) = channel();
        let mut session = Session::new(Worker::spec());
        authenticate(&mut session, transport, Limits::default());
        let api = RunsClient::new(session.client());
        let (handler, mut writes) = held();
        let open = api.events(1).after(first).process_with(handler).watch();
        let (watch, mut pipe) = tokio::join!(open, serve(&mut peer, first, 1));
        let mut watch = watch.unwrap();
        assert!(watch.caught_up());

        pipe.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
        // The replacement stream proves the client saw the failure. Its open stays unanswered here.
        let reopening = for_signal("the stream to reopen", peer.recv()).await.unwrap();
        assert!(watch.ready() && !watch.caught_up());
        let (again, mut peer) = mpsc::channel(1);
        again.try_send(reopening).unwrap();
        let mut pipe = serve(&mut peer, first, tail).await;

        assert_eq!(progress(&mut watch).await, Ok(1));
        assert_eq!(watch.caught_up(), tail == 1);
        if tail == 2 {
            let (method, value) = ("Runs.events".into(), "block".to_owned());
            let event = Event { method, source: first.source, position: tail, value };
            pipe.write(Frame::Value(encode(event).unwrap(), tail), LIMIT).await.unwrap();
            writes.started(tail).await.send(Ok(())).unwrap();
            assert_eq!(progress(&mut watch).await, Ok(tail));
            assert!(watch.caught_up());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_source_ends_the_old_watch_and_catches_up_at_its_own_tail() {
    // The replacement can be shorter or longer than the history already processed.
    for replacement in [1, 3] {
        let old = Publishers::new(LIMIT, Limits::default());
        publish(&old, 1);
        let saved = publish(&old, 1);
        let (mut session, api) = client(&old);
        let mut watch = api.events(1).after(saved).process_with(|_| async { panic!() }).watch().await.unwrap();
        assert!(watch.caught_up());

        let new = Publishers::new(LIMIT, Limits::default());
        for _ in 0..replacement {
            publish(&new, 1);
        }
        session.disconnected();
        authenticate(&mut session, connect(&new), Limits::default());
        let lost = Err(ProcessingError::Exchange(Error::GenerationLost));
        assert_eq!(progress(&mut watch).await, lost);
        assert!(!watch.caught_up());

        let (handler, mut writes) = held();
        let mut watch = api.events(1).process_with(handler).watch().await.unwrap();
        for position in 1..=replacement {
            assert!(!watch.caught_up());
            writes.started(position).await.send(Ok(())).unwrap();
            assert_eq!(progress(&mut watch).await, Ok(position));
        }
        assert!(watch.caught_up());
    }
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_evicts_history_catches_up_on_what_it_kept() {
    let rpc = Publishers::new(LIMIT, Limits::default());
    for _ in 0..10 {
        rpc.publish(RunsService::activity(), "a".repeat(1000)).unwrap();
    }
    let (_session, api) = client(&rpc);
    let (handler, mut writes) = held();
    let mut watch = api.activity().process_with(handler).watch().await.unwrap();
    let kept = watch.cursor().through + 1;
    assert!(kept > 1);

    for position in kept..=10 {
        assert!(!watch.caught_up());
        writes.started(position).await.send(Ok(())).unwrap();
        assert_eq!(progress(&mut watch).await, Ok(position));
    }
    assert!(watch.caught_up());
}

#[test]
fn room_for_the_last_report_is_part_of_the_same_limit() {
    let rpc = Publishers::new(4096, Limits::default());
    let topic = || RunsService::events(1);
    let ordinary = |size| rpc.publish_reserving(topic(), "x".repeat(size), 1024);
    assert_eq!(ordinary(3072), Err(Error::TooLarge));
    assert_eq!(ordinary(2700).unwrap().through, 1);
    assert_eq!(ordinary(500), Err(Error::Overloaded));
    assert_eq!(rpc.publish(topic(), "y".repeat(900)).unwrap().through, 2);
    assert_eq!(ordinary(1), Err(Error::Overloaded));
    assert_eq!(rpc.publish(topic(), "z".repeat(600)), Err(Error::Overloaded));
}
