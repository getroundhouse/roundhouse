use std::time::Duration;

use rrpc::{Context, Cursor, Domain, Error, EventFeed, HandlerResult, Handling, Inbox, Result, RetentionClient};

use crate::tests::channel;
use crate::{Limits, Outbox, Server, Session, Timeline};

struct Edition;
impl Domain for Edition {
    type Key = u64;

    const NAME: &'static str = "edition";
}

#[rrpc::service]
trait Reports {
    #[subscription(processing=exactly_once, ordering=Edition(item.0))]
    fn printed() -> Events<(u64, String), u64>;

    #[subscription(processing=exactly_once, ordering=Edition(item.0))]
    fn bound() -> Events<(u64, String), u64>;
}

#[rrpc::protocol(subscription_open_timeout=Duration::from_secs(3),subscription_read_timeout=Duration::from_secs(5))]
trait Press: Reports + rrpc::Retention {}

#[derive(Clone)]
struct Owner {
    limits: Limits,
    printed: Outbox<(u64, String)>,
    bound: Outbox<(u64, String)>,
}

impl Owner {
    fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    fn with_limits(limits: Limits) -> Self {
        let timeline = Timeline::default();
        Self {
            limits,
            printed: Outbox::new([1; 16], ReportsService::printed(), timeline.clone(), 2048, limits).unwrap(),
            bound: Outbox::new([2; 16], ReportsService::bound(), timeline, 2048, limits).unwrap(),
        }
    }

    fn connect(&self) -> super::tests::Peer {
        let (transport, mut peer) = channel();
        let server = Server::new(Press::server(self.clone()), self.limits);
        tokio::spawn(async move {
            while let Some(pipe) = peer.recv().await {
                let server = server.clone();
                tokio::spawn(async move {
                    let _ = server.serve(pipe).await;
                });
            }
        });
        transport
    }
}

impl Reports for Owner {
    fn printed(&self, cx: Context) -> impl Future<Output = Result<EventFeed<(u64, String), u64>>> + Send {
        std::future::ready(self.printed.open(&cx))
    }

    fn bound(&self, cx: Context) -> impl Future<Output = Result<EventFeed<(u64, String), u64>>> + Send {
        std::future::ready(self.bound.open(&cx))
    }
}

impl rrpc::Retention for Owner {
    fn release(&self, cx: Context, cursor: Cursor) -> impl Future<Output = HandlerResult<Cursor>> + Send {
        std::future::ready(self.printed.release(cursor).and_then(|released| cx.reply(released)))
    }
}

#[tokio::test(start_paused = true)]
async fn independent_releases_wait_for_local_gaps_and_replay_respects_shared_steps() {
    let owner = Owner::new();
    let first = owner.printed.publish((1, "page".into())).unwrap();
    owner.bound.publish((1, "binding".into())).unwrap();
    let second = owner.printed.publish((2, "another edition".into())).unwrap();
    let session = Session::new(owner.connect(), Limits::default());
    let api = Press::client(session.clone());
    let reports = ReportsClient::new(api.clone());
    let release = RetentionClient::new(api);
    let snapshot = reports.printed().snapshot().await.unwrap();
    let bound = reports.bound().snapshot().await.unwrap();
    let mut watch = reports.printed().after(first).watch().await.unwrap();
    assert_eq!(watch.next().await.unwrap().position, 2);
    assert_eq!(owner.printed.released().through, 0);

    let mut inbox = Inbox::default();
    let policy = &ReportsService::printed();
    assert!(matches!(inbox.handle(&bound.events[0], &ReportsService::bound()).unwrap(), Handling::WaitingFor(1)));
    assert!(matches!(inbox.handle(&snapshot.events[1],policy).unwrap(),Handling::Apply(c) if c.through==0));
    let mut restored: Inbox = rrpc::decode(&rrpc::encode(inbox).unwrap()).unwrap();
    assert!(matches!(restored.handle(&snapshot.events[1], policy).unwrap(), Handling::Duplicate(_)));
    assert!(matches!(restored.handle(&snapshot.events[0],policy).unwrap(),Handling::Apply(c) if c==second));
    assert!(matches!(restored.handle(&bound.events[0], &ReportsService::bound()).unwrap(), Handling::Apply(_)));
    for _ in 0..2 {
        assert_eq!(release.release(second).await.unwrap(), second);
    }
    assert_eq!(owner.bound.released().through, 0);
    assert_eq!(snapshot.end().unwrap(), second);
    session.replace(owner.connect()).unwrap();
    let third = owner.printed.publish((1, "next edition".into())).unwrap();
    assert_eq!(watch.next().await.unwrap().position, 3);
    assert_eq!(watch.cursor(), third);
    session.replace(Owner::new().connect()).unwrap();
    assert!(matches!(watch.next().await, Err(Error::GenerationLost)));
}

#[tokio::test(start_paused = true)]
async fn retention_refuses_before_allocating_a_timeline_step() {
    let owner = Owner::new();
    owner.printed.publish((1, "x".repeat(1100))).unwrap();
    assert_eq!(owner.printed.publish((1, "x".repeat(1100))), Err(Error::Overloaded));
    assert_eq!(owner.printed.publish((1, "x".repeat(3000))), Err(Error::TooLarge));
    let reports = ReportsClient::new(Press::client(Session::new(owner.connect(), owner.limits)));
    owner.bound.publish((1, "after rejected publishes".into())).unwrap();
    let bound = reports.bound().snapshot().await.unwrap();
    assert_eq!(bound.events[0].step.as_ref().unwrap().number, 2);
    let replacement = Owner::new();
    assert_eq!(replacement.printed.release(owner.printed.released()), Err(Error::GenerationLost));
}

#[tokio::test(start_paused = true)]
async fn processing_validates_the_declared_method_and_step_key_before_applying() {
    let owner = Owner::new();
    owner.printed.publish((4, "ink".into())).unwrap();
    let reports = ReportsClient::new(Press::client(Session::new(owner.connect(), Limits::default())));
    let mut snapshot = reports.printed().snapshot().await.unwrap();
    let event = &mut snapshot.events[0];
    let mut inbox = Inbox::default();
    let policy = &ReportsService::printed();
    assert!(matches!(inbox.handle(event, &ReportsService::bound()), Err(Error::Malformed)));
    event.value.0 = 8;
    assert!(matches!(inbox.handle(event, policy), Err(Error::Malformed)));
    event.step = None;
    assert!(matches!(inbox.handle(event, policy), Err(Error::Malformed)));
    assert_eq!(inbox.cursor(event.source).through, 0);
}

#[tokio::test(start_paused = true)]
async fn incremental_opening_keeps_committed_progress_across_timeout_without_advancing_the_fixed_target() {
    use std::sync::Arc;

    use parking_lot::Mutex;
    let owner = Owner::new();
    let cursor = owner.printed.released();
    for _ in 0..5 {
        owner.printed.publish((1, "x".repeat(64))).unwrap();
    }
    let limits = Limits { snapshot_bytes: 128, frame_bytes: 512, ..Limits::default() };
    let session = Session::new(owner.connect(), limits);
    let reports = ReportsClient::new(Press::client(session.clone()));
    assert!(matches!(reports.printed().snapshot().await, Err(Error::TooLarge)));
    let durable = Arc::new(Mutex::new(cursor));
    let store = durable.clone();
    let first = reports
        .printed()
        .after(cursor)
        .process_with(move |event| {
            let store = store.clone();
            async move {
                if event.position == 3 {
                    std::future::pending::<()>().await;
                }
                let mut saved = store.lock();
                *saved = saved.advance(event.source, event.position)?;
                Ok(*saved)
            }
        })
        .watch()
        .await;
    assert!(matches!(first, Err(Error::Timeout)));
    let resume = *durable.lock();
    assert_eq!(resume.through, 2);
    let source = owner.printed.clone();
    let mut watch = reports
        .printed()
        .after(resume)
        .process_with(move |event| {
            let source = source.clone();
            let store = durable.clone();
            async move {
                if event.position == 3 {
                    source.publish((1, "later".into()))?;
                }
                let mut saved = store.lock();
                *saved = saved.advance(event.source, event.position)?;
                Ok(*saved)
            }
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(watch.cursor().through, 5);
    assert_eq!(watch.next().await.unwrap().through, 6);
    assert_eq!(owner.printed.released(), cursor);

    reconnect_with_backlog(session, owner, limits).await;
    assert_eq!(watch.next().await.unwrap().through, 9);
}

async fn reconnect_with_backlog(session: Session, owner: Owner, limits: Limits) {
    let (replacement, mut peer) = channel();
    session.replace(replacement).unwrap();
    let stream = peer.recv().await.unwrap();
    for _ in 0..3 {
        owner.printed.publish((1, "later".into())).unwrap();
    }
    tokio::spawn(async move {
        let _ = Server::new(Press::server(owner), limits).serve(stream).await;
    });
}

#[tokio::test(start_paused = true)]
async fn a_finite_history_cannot_claim_more_progress_than_its_contents() {
    let (transport, mut peer) = channel();
    let reports = ReportsClient::new(Press::client(Session::new(transport, Limits::default())));
    let result = tokio::join!(reports.printed().snapshot(), async {
        let mut pipe = peer.recv().await.unwrap();
        let _: crate::frame::Start = pipe.read(2048).await.unwrap();
        let history: rrpc::History<(u64, String), u64> =
            rrpc::History { after: Owner::new().printed.released(), events: Vec::new() };
        let bytes = rrpc::encode(history).unwrap();
        pipe.write(crate::frame::Frame::Accepted { through: 1, size: bytes.len() as u64 }, 2048).await.unwrap();
        pipe.write(crate::frame::Frame::Page(bytes), 2048).await.unwrap();
    });
    assert!(matches!(result.0, Err(Error::Lagged)));
}

#[tokio::test(start_paused = true)]
async fn closing_a_gap_still_checks_the_already_committed_delivery() {
    use std::sync::Arc;

    use parking_lot::Mutex;
    let owner = Owner::new();
    owner.printed.publish((1, "one".into())).unwrap();
    let end = owner.printed.publish((2, "two".into())).unwrap();
    let session = Session::new(owner.connect(), Limits::default());
    let reports = ReportsClient::new(Press::client(session));
    let snapshot = reports.printed().snapshot().await.unwrap();
    let mut inbox = Inbox::default();
    let policy = ReportsService::printed();
    assert!(matches!(inbox.handle(&snapshot.events[1],&policy).unwrap(),Handling::Apply(c) if c.through==0));
    let restored: Inbox = rrpc::decode(&rrpc::encode(inbox).unwrap()).unwrap();
    let log = Arc::new(Mutex::new((restored, Vec::new())));
    let tx = log.clone();
    let watch = reports
        .printed()
        .after(snapshot.after)
        .process_with(move |event| {
            let mut state = tx.lock();
            let result = match state.0.handle(&event, &policy).unwrap() {
                Handling::Apply(c) => {
                    state.1.push((event.position, true));
                    Ok(c)
                }
                Handling::Duplicate(c) => {
                    state.1.push((event.position, false));
                    Ok(c)
                }
                Handling::WaitingFor(_) => Err(Error::Lagged),
            };
            std::future::ready(result)
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(watch.cursor(), end);
    assert_eq!(log.lock().1, [(1, true), (2, false)]);
}

#[tokio::test(start_paused = true)]
async fn silence_has_no_timeout_but_a_stuck_commit_does() {
    let owner = Owner::new();
    let session = Session::new(owner.connect(), Limits::default());
    let reports = ReportsClient::new(Press::client(session));
    let (started, mut observed) = tokio::sync::mpsc::channel(1);
    let mut watch = reports
        .printed()
        .process_with(move |event| {
            started.try_send(event.position).unwrap();
            std::future::pending()
        })
        .watch()
        .await
        .unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_hours(1)).await;
    owner.printed.publish((1, "one".into())).unwrap();
    assert_eq!(tokio::time::timeout(Duration::from_secs(1), observed.recv()).await.unwrap(), Some(1));
    assert_eq!(watch.next().await, Err(Error::Timeout));
    assert_eq!(watch.cursor().through, 0);
    assert_eq!(owner.printed.released().through, 0);
}

#[test]
fn direct_construction_also_requires_retained_ordered_sources() {
    use rrpc::Processing::{AtLeastOnce, AtMostOnce, BestEffort, ExactlyOnce};

    for processing in [BestEffort, AtMostOnce, AtLeastOnce, ExactlyOnce] {
        let make = |ordered| {
            let mut policy = ReportsService::printed();
            policy.processing = processing;
            if !ordered {
                policy.ordering = None;
            }
            Outbox::new([1; 16], policy, Timeline::default(), 1024, Limits::default())
        };
        assert_eq!(make(false).unwrap().publish((1, "ink".into())).unwrap().through, 1);
        if processing.retained() {
            assert_eq!(make(true).unwrap().publish((1, "ink".into())).unwrap().through, 1);
        } else {
            assert!(matches!(make(true), Err(Error::Unsupported)));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_retained_event_must_fit_the_delivery_frame_before_consuming_a_position_or_step() {
    use crate::frame::Frame;

    let limits = Limits { frame_bytes: 512, page_bytes: 128, ..Limits::default() };
    let owner = Owner::with_limits(limits);
    let first = owner.printed.publish((1, "x".repeat(256))).unwrap();
    let reports = ReportsClient::new(Press::client(Session::new(owner.connect(), limits)));
    let snapshot = reports.printed().snapshot().await.unwrap();
    let bytes = rrpc::encode(&snapshot.events[0]).unwrap();
    let size = rrpc::encode(Frame::Value(bytes, first.through)).unwrap().len();
    // Position and step 2 use the same CBOR widths as 1.
    let exact = 256 + limits.frame_bytes - size;
    assert_eq!(owner.printed.publish((1, "x".repeat(exact + 1))), Err(Error::TooLarge));
    let end = owner.printed.publish((1, "x".repeat(exact))).unwrap();
    assert_eq!(end.through, 2);
    let watch = reports
        .printed()
        .after(first)
        .process_with(move |event| {
            assert_eq!(event.step.unwrap().number, 2);
            std::future::ready(first.advance(event.source, event.position))
        })
        .watch()
        .await
        .unwrap();
    assert_eq!(watch.cursor(), end);
}
