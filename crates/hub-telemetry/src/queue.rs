use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TrySendError};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::telemetry::{Batch, Receipt};
use protocol::model::DeviceId;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};

use super::admission::{Admission, PER_SIGNAL};
use super::client::Client;
use super::database::{Collection, Database, Latest, Target};
use super::query::{Cache, QueryError};

/// At most 32 batches can wait across all workers. Callers with a busy store
/// keep unsent data in the producer's existing allowance.
const WAITING: usize = 32;
/// Share one flush and commit across reports without delaying the first by more than a quarter of a sample interval.
const BATCH_WITHIN: Duration = Duration::from_millis(250);
/// Don't hold up the other sections of a diagnostic snapshot behind a slow disk.
const READ_WITHIN: Duration = Duration::from_millis(250);

pub struct Store {
    hub: String,
    sequence: AtomicU64,
    dir: Option<PathBuf>,
    admission: Mutex<Admission>,
    workers: Arc<Semaphore>,
    pub(super) reader: Arc<Semaphore>,
    pub(super) results: Mutex<Cache>,
    writer: Mutex<Option<mpsc::SyncSender<Job>>>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            hub: uuid::Uuid::new_v4().to_string(),
            sequence: AtomicU64::new(0),
            dir: None,
            admission: Mutex::default(),
            workers: Arc::new(Semaphore::new(WAITING)),
            reader: Arc::new(Semaphore::new(1)),
            results: Mutex::default(),
            writer: Mutex::default(),
        }
    }
}

enum Job {
    Connect(oneshot::Sender<duckdb::Connection>),
    Client(Client, Batch, i64, Arc<()>, oneshot::Sender<Receipt>),
    Write(Write),
    Read(Lookup, OwnedSemaphorePermit, oneshot::Sender<Option<Latest>>),
}

struct Write {
    input: Collection,
    deadline: Instant,
    _slot: OwnedSemaphorePermit,
    committed: oneshot::Sender<()>,
}

enum Lookup {
    Hub(String),
    Remote(Target),
}

impl Lookup {
    fn read(&self, db: &Database) -> Option<Latest> {
        match self {
            Self::Hub(source) => db.latest_hub(source),
            Self::Remote(target) => db.latest(target),
        }
        .ok()
        .flatten()
    }
}

impl Store {
    pub fn in_dir(data: &Path) -> Self {
        Self { dir: Some(data.join("telemetry")), ..Self::default() }
    }

    /// Use the device authenticated by the hub. The writer checks the same
    /// registration when it takes the batch and again before committing it.
    pub async fn client(
        &self,
        device: DeviceId,
        batch: Batch,
        received_ms: i64,
        registered: impl Fn() -> bool + Send + 'static,
    ) -> Receipt {
        let client = Client { device, registered: Box::new(registered) };
        let receipt = self.submit_client(client, batch, received_ms).await;
        let failures = self.admission.lock().observe(&receipt);
        if let Some((retries, rejected)) = failures {
            tracing::warn!(name:"telemetry.delivery_failed", retries, rejected, "Couldn't accept client telemetry");
        }
        receipt
    }

    async fn submit_client(&self, access: Client, batch: Batch, now: i64) -> Receipt {
        let permit = match self.admission.lock().accept(&access.device, &batch, Instant::now()) {
            Ok(permit) => permit,
            Err(receipt) => return receipt,
        };
        let (reply, result) = oneshot::channel();
        if !self.submit(Job::Client(access, batch, now, permit, reply)) {
            return Receipt::Retry;
        }
        result.await.unwrap_or(Receipt::Retry)
    }

    /// The SDK's collection thread must never wait on `DuckDB`. A skipped write
    /// leaves a gap in this hub process's sequence.
    pub fn record_hub(&self, bytes: &[u8], received_ms: i64) {
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let Some(points) = super::Readings::local(bytes) else { return };
        let _ = self.write(Collection {
            source: self.hub.clone(),
            location: None,
            sequence,
            dropped: None,
            received_ms,
            age_ms: 0,
            points,
        });
    }

    pub async fn record(&self, collection: Collection) -> bool {
        let Some(committed) = self.write(collection) else { return false };
        committed.await.is_ok()
    }

    fn write(&self, collection: Collection) -> Option<oneshot::Receiver<()>> {
        let (reply, committed) = oneshot::channel();
        let slot = self.workers.clone().try_acquire_owned().ok()?;
        let write = Write { input: collection, deadline: Instant::now() + BATCH_WITHIN, _slot: slot, committed: reply };
        self.submit(Job::Write(write)).then_some(committed)
    }

    pub async fn latest_hub(&self) -> Option<Latest> {
        self.read(Lookup::Hub(self.hub.clone())).await
    }

    pub async fn latest(&self, target: Target) -> Option<Latest> {
        self.read(Lookup::Remote(target)).await
    }

    async fn read(&self, target: Lookup) -> Option<Latest> {
        let (reply, result) = oneshot::channel();
        let slot = self.workers.clone().try_acquire_owned().ok()?;
        if !self.submit(Job::Read(target, slot, reply)) {
            return None;
        }
        tokio::time::timeout(READ_WITHIN, result).await.ok()?.ok()?
    }

    // Opening through the writer gives readers the same database even in memory
    // or just after startup, before this process has received a batch.
    pub(super) async fn connect(&self) -> Result<duckdb::Connection, QueryError> {
        let (reply, result) = oneshot::channel();
        if !self.submit(Job::Connect(reply)) {
            return Err(QueryError::Busy);
        }
        result.await.map_err(|_| QueryError::Unavailable)
    }

    fn submit(&self, job: Job) -> bool {
        let mut writer = self.writer.lock();
        let job = match writer.as_ref() {
            None => job,
            Some(sender) => match sender.try_send(job) {
                Ok(()) => return true,
                Err(TrySendError::Full(_)) => return false,
                Err(TrySendError::Disconnected(job)) => job,
            },
        };
        // No database or thread for hubs with no telemetry.
        if matches!(job, Job::Read(..)) {
            return false;
        }
        let (send, receive) = mpsc::sync_channel(WAITING + 3 * PER_SIGNAL);
        let dir = self.dir.clone();
        if std::thread::Builder::new().name("telemetry".into()).spawn(move || serve(dir.as_deref(), &receive)).is_err()
        {
            return false;
        }
        let submitted = send.try_send(job).is_ok();
        *writer = Some(send);
        submitted
    }
}

fn serve(dir: Option<&Path>, jobs: &mpsc::Receiver<Job>) {
    let mut database = None;
    let mut warned = false;
    let mut pending = Vec::<Write>::new();
    loop {
        // Reads and client writes can run during the window. Neither moves its deadline.
        let job = if let Some(first) = pending.first() {
            first.deadline.checked_duration_since(Instant::now()).and_then(|wait| jobs.recv_timeout(wait).ok())
        } else {
            let Ok(job) = jobs.recv() else { return };
            Some(job)
        };
        if database.is_none() && !matches!(job, Some(Job::Write(_))) {
            database = Database::open(dir).ok();
        }
        let saved = match job {
            Some(Job::Write(write)) => {
                pending.push(write);
                continue;
            }
            None => {
                let writes = std::mem::take(&mut pending);
                database.as_mut().is_some_and(|db| commit(db, writes))
            }
            Some(Job::Connect(reply)) => {
                if !reply.is_closed()
                    && let Some(db) = &database
                    && let Ok(reader) = db.connection.try_clone()
                {
                    let _ = reply.send(reader);
                }
                continue;
            }
            Some(Job::Read(target, _slot, reply)) => {
                if !reply.is_closed() {
                    let _ = reply.send(database.as_ref().and_then(|db| target.read(db)));
                }
                continue;
            }
            Some(Job::Client(access, batch, now, permit, reply)) => {
                // Dropping the reply also wakes the caller, which can retry immediately.
                if reply.is_closed() || !(access.registered)() {
                    drop(permit);
                    continue;
                }
                let receipt = database.as_mut().and_then(|db| db.client(&access, &batch, now).ok());
                drop(permit);
                if let Some(receipt) = receipt {
                    let _ = reply.send(receipt);
                    true
                } else {
                    false
                }
            }
        };
        if !saved {
            database = None;
            if !warned {
                tracing::warn!(name: "telemetry.store_unavailable", "Couldn't save telemetry");
            }
        }
        warned = !saved;
    }
}

// Dropping the whole group on error asks every waiting worker to retry.
fn commit(db: &mut Database, writes: Vec<Write>) -> bool {
    if db.record_all(writes.iter().map(|w| &w.input)).is_err() {
        return false;
    }
    for write in writes {
        let _ = write.committed.send(());
    }
    true
}

#[tokio::test(start_paused = true)]
async fn a_stalled_writer_leaves_memory_unknown_after_250_ms() {
    let (send, _unread) = mpsc::sync_channel(1);
    let store = Store { writer: Mutex::new(Some(send)), ..Store::default() };
    let start = tokio::time::Instant::now();

    let result = tokio::time::timeout(Duration::from_secs(1), store.latest(super::tests::target())).await;

    assert_eq!(result.unwrap(), None);
    assert_eq!(start.elapsed(), Duration::from_millis(250));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{sample, target};

    fn write(input: Collection, deadline: Instant) -> (Write, oneshot::Receiver<()>) {
        let (committed, receipt) = oneshot::channel();
        let slot = Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap();
        (Write { input, deadline, _slot: slot, committed }, receipt)
    }

    #[test]
    fn a_failed_client_write_releases_its_slot_before_waking_the_caller() {
        use std::sync::{OnceLock, Weak};
        use std::task::{Context, Wake, Waker};

        use protocol::client::telemetry::Signal;

        struct OnWake {
            permit: Weak<()>,
            released: OnceLock<bool>,
        }

        impl Wake for OnWake {
            fn wake(self: Arc<Self>) {
                self.released.set(self.permit.strong_count() == 0).unwrap();
            }
        }

        let blocked = tempfile::NamedTempFile::new().unwrap();
        for (dir, registered) in [(Some(blocked.path()), true), (None, false)] {
            let (send, jobs) = mpsc::sync_channel(1);
            let access = Client { device: "phone".into(), registered: Box::new(move || registered) };
            let batch = crate::testing::batch(Signal::Logs, 1);
            let permit = Arc::new(());
            let check = Arc::new(OnWake { permit: Arc::downgrade(&permit), released: OnceLock::new() });
            let waker = Waker::from(check.clone());
            let (reply, mut result) = oneshot::channel();
            send.try_send(Job::Client(access, batch, 0, permit, reply)).unwrap();
            drop(send);
            assert!(std::pin::Pin::new(&mut result).poll(&mut Context::from_waker(&waker)).is_pending());

            serve(dir, &jobs);

            assert_eq!(check.released.get(), Some(&true), "registered = {registered}");
        }
    }

    #[test]
    fn a_read_sees_committed_values_and_closing_the_queue_saves_the_rest() {
        let (send, jobs) = mpsc::sync_channel(4);
        let (first, saved) = write(sample(1, 1000, 10), Instant::now().checked_sub(BATCH_WITHIN).unwrap());
        let (second, final_receipt) = write(sample(2, 2000, 20), Instant::now() + waiting::LIMIT);
        let (reply, reading) = oneshot::channel();
        let (connection, reader) = oneshot::channel();
        let permit = Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap();
        send.try_send(Job::Write(first)).unwrap();
        send.try_send(Job::Write(second)).unwrap();
        send.try_send(Job::Read(Lookup::Remote(target()), permit, reply)).unwrap();
        send.try_send(Job::Connect(connection)).unwrap();
        drop(send);

        serve(None, &jobs);

        saved.blocking_recv().unwrap();
        assert_eq!(reading.blocking_recv().unwrap().unwrap().resident_bytes, Some(10));
        final_receipt.blocking_recv().unwrap();
        let db = reader.blocking_recv().unwrap();
        let count: u64 = db.query_row("SELECT count(*) AS n FROM process_metrics", [], |r| r.get("n")).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn failed_cleanup_rolls_back_all_sources_and_withholds_both_receipts_until_retry() {
        let mut db = Database::open(None).unwrap();
        // Cleanup runs after the appender flushes, inside the same transaction.
        db.connection.execute_batch("DROP TABLE client_logs").unwrap();
        let group = || {
            let (a, first) = write(sample(1, 1000, 10), Instant::now());
            let b = Collection { source: "worker-b".into(), ..sample(1, 1000, 20) };
            let (b, second) = write(b, Instant::now());
            (vec![a, b], [first, second])
        };
        let (writes, replies) = group();
        assert!(!commit(&mut db, writes));
        for reply in replies {
            assert!(reply.blocking_recv().is_err());
        }
        let other = Target { worker: "worker-b".into(), ..target() };
        assert!(db.latest(&target()).unwrap().is_none());
        assert!(db.latest(&other).unwrap().is_none());

        db.connection.execute_batch(include_str!("schema.sql")).unwrap();
        let (writes, replies) = group();
        assert!(commit(&mut db, writes));
        for reply in replies {
            reply.blocking_recv().unwrap();
        }
        assert_eq!(db.latest(&target()).unwrap().unwrap().resident_bytes, Some(10));
        assert_eq!(db.latest(&other).unwrap().unwrap().resident_bytes, Some(20));
    }
}
