//! One press publishes each order's pages and completion in order. Only the
//! desk responsible for recording them may open a processing watch.

use std::future::ready;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rrpc::{Context, Cursor, Error, Event, EventFeed, ProcessedWatch, ProcessingError, Result};
use rrpc_runtime::{Limits, Publishers, Session};
use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;

use super::orders::OrderId;
use super::transport::local;

// Bound registration and the final drain if the desk goes away.
const WAIT: Duration = Duration::from_secs(3);

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
enum Printed {
    #[n(1)]
    Page(#[n(1)] String),
    #[n(2)]
    Finished,
}

#[rrpc::service]
trait Output {
    #[subscription(processing = exactly_once)]
    fn events(order: OrderId) -> Events<Printed, u64>;
}

#[rrpc::protocol(subscription_open_timeout = WAIT, subscription_read_timeout = WAIT)]
trait Press: Output {}

struct Printer(Publishers);

impl Output for Printer {
    fn events(&self, cx: Context, order: OrderId) -> impl Future<Output = Result<EventFeed<Printed, u64>>> {
        ready(self.0.open(OutputService::events(order), &cx))
    }
}

fn connect(rpc: &Publishers) -> (Session, OutputClient) {
    // Only the authorized recording desk gets this router. Its acknowledgements release history.
    let session = local(Press::server(Printer(rpc.clone())));
    let client = OutputClient::new(session.client());
    (session, client)
}

async fn follow(
    client: &OutputClient,
    order: OrderId,
    log: Log,
) -> std::result::Result<ProcessedWatch, ProcessingError> {
    let mut events = client.events(order);
    if let Some(saved) = log.last(order).await? {
        events = events.after(saved);
    }
    events.process_with(move |event| log.clone().record(order, event)).watch().await
}

#[derive(Clone)]
struct Log(Arc<Mutex<Connection>>);

impl Log {
    async fn record(self, order: OrderId, event: Event<Printed, u64>) -> Result<()> {
        // The cursor lives on the row it describes. A single insert commits both.
        let cursor = rrpc::encode(event.cursor())?;
        let body = rrpc::encode(event.value)?;
        self.run(move |db| {
            db.execute("INSERT INTO log (order_id, cursor, body) VALUES (?, ?, ?)", params![order.0, cursor, body])?;
            Ok(())
        })
        .await
    }

    #[expect(clippy::disallowed_methods, reason = "the standalone log reads its single cursor column by name")]
    async fn last(&self, order: OrderId) -> Result<Option<Cursor>> {
        let bytes: Option<Vec<u8>> = self
            .run(move |db| {
                db.query_row("SELECT cursor FROM log WHERE order_id = ? ORDER BY seq DESC LIMIT 1", [order.0], |row| {
                    row.get("cursor")
                })
                .optional()
            })
            .await?;
        bytes.as_deref().map(rrpc::decode).transpose()
    }

    async fn open(path: &Path) -> Self {
        let path = path.to_path_buf();
        let db = spawn_blocking(move || -> rusqlite::Result<Connection> {
            let db = Connection::open(path)?;
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS log (
                seq INTEGER PRIMARY KEY, order_id BLOB NOT NULL, cursor BLOB NOT NULL, body BLOB NOT NULL
            )",
            )?;
            Ok(db)
        })
        .await
        .unwrap()
        .unwrap();
        Self(Arc::new(Mutex::new(db)))
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T> {
        let db = self.0.clone().lock_owned().await;
        spawn_blocking(move || work(&db)).await.map_err(|_| Error::Internal)?.map_err(|_| Error::Internal)
    }

    #[expect(clippy::disallowed_methods, reason = "the standalone log reads its single body column by name")]
    async fn entries(&self, order: OrderId) -> Vec<Printed> {
        let rows: Vec<Vec<u8>> = self
            .run(move |db| {
                db.prepare("SELECT body FROM log WHERE order_id = ? ORDER BY seq")?
                    .query_map([order.0], |row| row.get("body"))?
                    .collect()
            })
            .await
            .unwrap();
        rows.iter().map(|row| rrpc::decode(row).unwrap()).collect()
    }
}

#[tokio::test]
async fn a_failed_write_ends_the_watch_and_a_fresh_desk_resumes_after_the_last_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    let rpc = Publishers::new(4096, Limits::default());
    let order = OrderId::new();
    let topic = || OutputService::events(order);
    let first = rpc.publish(topic(), Printed::Page("Cover".into())).unwrap();
    {
        let log = Log::open(&path).await;
        let (_session, client) = connect(&rpc);
        let mut watch = follow(&client, order, log.clone()).await.unwrap();
        assert_eq!(watch.cursor().through, 0);
        assert_eq!(watch.next().await.unwrap(), first);

        log.run(|db| db.execute_batch("PRAGMA query_only = ON")).await.unwrap();
        let second = rpc.publish(topic(), Printed::Page("Inside".into())).unwrap();
        assert_eq!(watch.next().await, Err(ProcessingError::Handler { cursor: second, cause: Error::Internal }));
        assert_eq!(log.last(order).await.unwrap(), Some(first));
        assert_eq!(log.entries(order).await, [Printed::Page("Cover".into())]);
    }

    let end = rpc.publish(topic(), Printed::Finished).unwrap();
    let log = Log::open(&path).await;
    let (_session, client) = connect(&rpc);
    let mut watch = follow(&client, order, log.clone()).await.unwrap();
    assert_eq!(watch.cursor(), first);
    while watch.cursor().through < end.through {
        watch.next().await.unwrap();
    }
    assert_eq!(watch.cursor(), end);
    assert_eq!(
        log.entries(order).await,
        [Printed::Page("Cover".into()), Printed::Page("Inside".into()), Printed::Finished,]
    );

    waiting::task::for_signal("recovered events to flush", rpc.flush()).await.unwrap();
    drop(watch);
    rpc.retire(topic()).unwrap();
    rpc.publish(topic(), Printed::Page("New run".into())).unwrap();
    // Stop here. The new press run cannot supply missing pages from the old one.
    assert_eq!(follow(&client, order, log).await.err(), Some(ProcessingError::Exchange(Error::GenerationLost)));
}

#[tokio::test]
async fn a_commit_survives_a_disconnect_before_its_acknowledgement_even_if_no_more_pages_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    let order = OrderId::new();
    let rpc = Publishers::new(4096, Limits::default());
    let end = rpc.publish(OutputService::events(order), Printed::Finished).unwrap();
    {
        let (_session, client) = connect(&rpc);
        let log = Log::open(&path).await;
        let committed = Arc::new(tokio::sync::Notify::new());
        let signal = committed.clone();
        let watch = client
            .events(order)
            .process_with(move |event| {
                let log = log.clone();
                let signal = signal.clone();
                async move {
                    log.record(order, event).await?;
                    signal.notify_one();
                    // Lose the consumer before returning success to rRPC.
                    std::future::pending().await
                }
            })
            .watch()
            .await
            .unwrap();
        waiting::task::for_signal("event to commit", committed.notified()).await;
        drop(watch);
    }
    let (_session, client) = connect(&rpc);
    let log = Log::open(&path).await;
    assert_eq!(client.events(order).snapshot().await.unwrap().events.len(), 1);
    let watch = follow(&client, order, log.clone()).await.unwrap();
    assert_eq!(watch.cursor(), end);
    waiting::task::for_signal("recovered events to flush", rpc.flush()).await.unwrap();
    assert_eq!(log.entries(order).await, [Printed::Finished]);
}
