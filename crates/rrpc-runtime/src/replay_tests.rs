use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc::{Context, Cursor, Error, EventFeed, ProcessingError, Result};
use tokio::sync::Notify;

use crate::tests::{Peer, authenticate, channel, ready_session};
use crate::{Channel, Limits, Publishers, Server, Session};

#[rrpc::service]
pub(super) trait Runs {
    #[subscription(processing = exactly_once)]
    fn events(chat: u64) -> Events<String, u64>;
    #[subscription(processing = at_least_once)]
    fn audit() -> Events<String, u64>;
    #[subscription(processing = at_most_once)]
    fn activity() -> Events<String, u64>;
    #[subscription(processing = best_effort)]
    fn preview() -> Events<String, u64>;
}

#[rrpc::protocol(subscription_open_timeout = Duration::from_secs(3), subscription_read_timeout = Duration::from_secs(5))]
pub(super) trait Worker: Runs {}

impl Runs for Publishers {
    fn events(&self, cx: Context, chat: u64) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        if chat == 0 {
            return std::future::ready(Err(Error::Unauthorized));
        }
        std::future::ready(self.open(RunsService::events(chat), &cx))
    }

    fn audit(&self, cx: Context) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        std::future::ready(self.open(RunsService::audit(), &cx))
    }

    fn activity(&self, cx: Context) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        std::future::ready(self.open(RunsService::activity(), &cx))
    }

    fn preview(&self, cx: Context) -> impl Future<Output = Result<EventFeed<String, u64>>> {
        std::future::ready(self.open(RunsService::preview(), &cx))
    }
}

pub(super) fn connect(rpc: &Publishers) -> Peer {
    let (transport, peer) = channel();
    tokio::spawn(Server::new(Worker::server(rpc.clone()), Limits::default()).serve_pipes(peer));
    transport
}

pub(super) fn client(rpc: &Publishers) -> (Session, RunsClient) {
    let mut session = Session::new(Worker::spec());
    authenticate(&mut session, connect(rpc), Limits::default());
    let api = RunsClient::new(session.client());
    (session, api)
}

pub(super) fn publish(rpc: &Publishers, chat: u64) -> Cursor {
    rpc.publish(RunsService::events(chat), "block".into()).unwrap()
}

pub(super) async fn pending(rpc: &Publishers) {
    let mut flush = std::pin::pin!(rpc.flush());
    tokio::select! {
        biased;
        result = &mut flush => panic!("flush finished unexpectedly: {result:?}"),
        () = tokio::time::advance(Duration::from_secs(1)) => {}
    }
}

#[tokio::test(start_paused = true)]
async fn one_blocked_chat_does_not_hold_another_chats_history() {
    let rpc = Publishers::new(4096, Limits::default());
    let a = publish(&rpc, 1);
    let b = publish(&rpc, 2);
    assert_ne!(a.source, b.source);
    let (_session, api) = client(&rpc);
    let wait = Arc::new(Notify::new());
    let gate = wait.clone();
    let mut blocked = api
        .events(1)
        .process_with(move |_| {
            let gate = gate.clone();
            async move {
                gate.notified().await;
                Ok(())
            }
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(blocked.cursor().through, 0);
    let mut watch = api.events(2).process_with(|_| async { Ok(()) }).watch().await.unwrap();
    for _ in 0..5 {
        publish(&rpc, 2);
    }
    while watch.cursor().through < 6 {
        watch.next().await.unwrap();
    }
    pending(&rpc).await;
    assert!(api.events(2).snapshot().await.unwrap().events.is_empty());
    assert_eq!(api.events(1).snapshot().await.unwrap().end().unwrap(), a);
    wait.notify_one();
    assert_eq!(blocked.next().await.unwrap(), a);
    rpc.flush().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn handler_errors_end_the_watch_during_backlog_and_live_processing() {
    for cause in [Error::Disconnected, Error::Lagged] {
        let rpc = Publishers::new(4096, Limits::default());
        let (_session, api) = client(&rpc);
        let mut live = api.events(1).process_with(move |_| async move { Err(cause) }).watch().await.unwrap();
        let cursor = publish(&rpc, 1);
        let expected = ProcessingError::Handler { cursor, cause };
        assert_eq!(live.next().await, Err(expected));
        let mut backlog = api.events(1).process_with(move |_| async move { Err(cause) }).watch().await.unwrap();
        assert_eq!(backlog.next().await, Err(expected));
        pending(&rpc).await;
        let _retry = api.events(1).process_with(|_| async { Ok(()) }).watch().await.unwrap();
        rpc.flush().await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn only_an_authorized_processing_open_can_release_a_saved_cursor_without_more_events() {
    let rpc = Publishers::new(4096, Limits::default());
    let saved = publish(&rpc, 1);
    let (_session, api) = client(&rpc);
    assert!(api.events(1).after(saved).snapshot().await.unwrap().events.is_empty());
    let _raw = api.events(1).after(saved).watch().await.unwrap();
    for (chat, cursor, error) in [
        (0, saved, Error::Unauthorized),
        (1, Cursor { through: 2, ..saved }, Error::GenerationLost),
        (
            1,
            Cursor { source: publish(&Publishers::new(4096, Limits::default()), 1).source, ..saved },
            Error::GenerationLost,
        ),
    ] {
        let result = api.events(chat).after(cursor).process_with(|_| async { panic!() }).watch().await;
        assert_eq!(result.err(), Some(ProcessingError::Exchange(error)));
    }
    pending(&rpc).await;
    let _watch = api.events(1).after(saved).process_with(|_| async { panic!() }).watch().await.unwrap();
    rpc.flush().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_redial_preserves_the_handler_in_the_backlog_and_live() {
    for backlog in [false, true] {
        let rpc = Publishers::new(4096, Limits::default());
        if backlog {
            publish(&rpc, 1);
        }
        let (mut session, api) = client(&rpc);
        let entered = Arc::new(Notify::new());
        let gate = Arc::new(Notify::new());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (started, wait, log) = (entered.clone(), gate.clone(), calls.clone());
        let _watch = api
            .events(1)
            .process_with(move |event| {
                let wait = wait.clone();
                log.lock().push(event.position);
                started.notify_one();
                async move {
                    wait.notified().await;
                    Ok(())
                }
            })
            .watch()
            .await
            .unwrap();
        if !backlog {
            publish(&rpc, 1);
        }
        entered.notified().await;
        session.disconnected();
        authenticate(&mut session, connect(&rpc), Limits::default());
        tokio::time::advance(crate::tests::READ * 2).await;
        gate.notify_one();
        tokio::time::timeout(Duration::from_secs(2), rpc.flush()).await.unwrap().unwrap();
        assert_eq!(*calls.lock(), [1]);
    }
}

#[tokio::test(start_paused = true)]
async fn flush_excludes_later_publications_and_rolling_streams() {
    let rpc = Publishers::new(4096, Limits::default());
    rpc.publish(RunsService::audit(), "first".into()).unwrap();
    let (_session, api) = client(&rpc);
    let mut flush = std::pin::pin!(rpc.flush());
    tokio::select! {
        biased;
        _ = &mut flush => panic!(),
        () = tokio::task::yield_now() => {}
    }
    publish(&rpc, 1);
    let _watch = api.audit().process_with(|_| async { Ok(()) }).watch().await.unwrap();
    flush.await.unwrap();
    pending(&rpc).await;
    let _more = api.events(1).process_with(|_| async { Ok(()) }).watch().await.unwrap();
    let saved = rpc.publish(RunsService::activity(), "start".into()).unwrap();
    for _ in 0..10 {
        rpc.publish(RunsService::activity(), "a".repeat(1000)).unwrap();
        rpc.publish(RunsService::preview(), "b".repeat(1000)).unwrap();
    }
    rpc.flush().await.unwrap();
    for (read, last) in [(api.activity().after(saved), 11), (api.preview(), 10)] {
        let mut watch = read
            .process_with(|event| async move {
                assert!(event.position > 1);
                Ok(())
            })
            .watch()
            .await
            .unwrap();
        while watch.cursor().through < last {
            watch.next().await.unwrap();
        }
        assert_eq!(watch.cursor().through, last);
    }
}

#[tokio::test(start_paused = true)]
async fn more_than_sixty_four_chats_reopen_with_independent_cursors() {
    let rpc = Publishers::new(4096, Limits::default());
    let (mut session, api) = client(&rpc);
    let mut watches = Vec::new();
    for chat in 1..=100 {
        watches.push(api.events(chat).process_with(|_| async { Ok(()) }).watch().await.unwrap());
    }
    session.disconnected();
    assert!(watches.iter().all(|watch| !watch.ready()));
    for chat in 1..=100 {
        publish(&rpc, chat);
    }
    authenticate(&mut session, connect(&rpc), Limits::default());
    tokio::time::timeout(Duration::from_secs(3), rpc.flush()).await.unwrap().unwrap();
    for watch in &mut watches {
        assert_eq!(watch.next().await.unwrap().through, 1);
    }
}

#[tokio::test(start_paused = true)]
async fn rejected_publications_consume_neither_capacity_nor_positions() {
    let rpc = Publishers::new(600, Limits { frame_bytes: 512, ..Limits::default() });
    let send = |len| rpc.publish(RunsService::events(1), "a".repeat(len));
    assert_eq!(send(512), Err(Error::TooLarge));
    assert_eq!(send(300).unwrap().through, 1);
    assert_eq!(send(300), Err(Error::Overloaded));
    let (_session, api) = client(&rpc);
    let _watch = api.events(1).process_with(|_| async { Ok(()) }).watch().await.unwrap();
    rpc.flush().await.unwrap();
    assert_eq!(send(300).unwrap().through, 2);
}

#[tokio::test(start_paused = true)]
async fn a_disconnect_before_an_acknowledgement_repeats_it_after_replacement_without_repeating_the_effect() {
    let rpc = Publishers::new(4096, Limits::default());
    let (transport, mut receiver) = channel();
    let mut session = Session::new(Worker::spec());
    authenticate(&mut session, transport, Limits::default());
    let api = RunsClient::new(session.client());
    let server = Server::new(Worker::server(rpc.clone()), Limits::default());
    let task = tokio::spawn(async move { server.serve(receiver.recv().await.unwrap()).await });
    let (entered, mut recorded) = tokio::sync::mpsc::channel(1);
    let gate = Arc::new(Notify::new());
    let wait = gate.clone();
    let mut watch = api
        .events(1)
        .process_with(move |event| {
            let wait = wait.clone();
            entered.try_send(event.cursor()).unwrap();
            async move {
                wait.notified().await;
                Ok(())
            }
        })
        .watch()
        .await
        .unwrap();
    let first = publish(&rpc, 1);
    assert_eq!(recorded.recv().await, Some(first));
    session.disconnected();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    gate.notify_one();
    pending(&rpc).await;
    authenticate(&mut session, connect(&rpc), Limits::default());
    tokio::time::timeout(Duration::from_secs(2), rpc.flush()).await.unwrap().unwrap();
    assert_eq!(watch.next().await.unwrap(), first);
    assert!(recorded.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_duplicate_delivery_only_repeats_the_handler_in_the_two_modes_that_allow_it() {
    use rrpc::{Event, History, SourceId, encode};

    use crate::frame::Frame;
    let (transport, mut peer) = channel();
    let session = ready_session(Worker::spec(), &Channel::new(transport, Limits::default()));
    let api = RunsClient::new(session.client());
    let source = SourceId { source: [1; 16], generation: [2; 16] };
    let history: History<String, u64> = History { after: Cursor { source, through: 0 }, events: Vec::new() };
    for (read, repeats) in [(api.events(1), false), (api.activity(), false), (api.preview(), true), (api.audit(), true)]
    {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        let open = read
            .process_with(move |event| {
                log.lock().push(event.position);
                std::future::ready(Ok(()))
            })
            .watch();
        let send = async {
            let bytes = encode(&history).unwrap();
            let (request, mut pipe) = crate::tests::begin(&mut peer, 1, bytes.len() as u64).await;
            pipe.write(Frame::Page(bytes), 4096).await.unwrap();
            for position in [1u64, 1, 2] {
                let event = Event { method: request.name.clone(), source, position, value: "event".to_owned() };
                pipe.write(Frame::Value(encode(&event).unwrap(), position), 4096).await.unwrap();
            }
            pipe
        };
        let (watch, _pipe) = tokio::join!(open, send);
        let mut watch = watch.unwrap();
        while watch.cursor().through < 2 {
            watch.next().await.unwrap();
        }
        assert_eq!(calls.lock().as_slice(), if repeats { &[1, 1, 2][..] } else { &[1, 2][..] });
    }
}

#[tokio::test(start_paused = true)]
async fn a_fresh_consumer_resumes_a_large_backlog_after_the_last_atomic_write() {
    let rpc = Publishers::new(4096, Limits::default());
    let first = publish(&rpc, 1);
    let second = publish(&rpc, 1);
    let limits = Limits { snapshot_bytes: 128, ..Limits::default() };
    let original = ready_session(Worker::spec(), &Channel::new(connect(&rpc), limits));
    let api = RunsClient::new(original.client());
    assert!(matches!(api.events(1).snapshot().await, Err(Error::TooLarge)));
    let rows = Arc::new(Mutex::new(Vec::new()));
    let store = rows.clone();
    let mut interrupted = api
        .events(1)
        .process_with(move |event| {
            let store = store.clone();
            async move {
                if event.position == 2 {
                    std::future::pending::<()>().await;
                }
                store.lock().push((event.cursor(), event.value));
                Ok(())
            }
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(interrupted.next().await.unwrap(), first);
    drop(interrupted);
    drop((api, original));
    let saved = rows.lock().last().unwrap().0;
    assert_eq!(saved, first);
    let (mut session, replacement) = client(&rpc);
    let store = rows.clone();
    let mut watch = replacement
        .events(1)
        .after(saved)
        .process_with(move |event| {
            let store = store.clone();
            async move {
                // Local writes can outlive the read budget on both open and reconnect.
                tokio::time::advance(crate::tests::READ * 2).await;
                store.lock().push((event.cursor(), event.value));
                Ok(())
            }
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(watch.cursor(), saved);
    assert_eq!(watch.next().await.unwrap(), second);
    session.disconnected();
    authenticate(&mut session, connect(&rpc), Limits::default());
    let third = publish(&rpc, 1);
    while watch.cursor().through < third.through {
        watch.next().await.unwrap();
    }
    assert_eq!(watch.cursor(), third);
    rpc.flush().await.unwrap();
    assert_eq!(rows.lock().iter().map(|(cursor, _)| cursor.through).collect::<Vec<_>>(), [1, 2, 3]);
}
