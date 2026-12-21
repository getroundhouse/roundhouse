use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::telemetry::{Batch, Receipt};
use protocol::model::DeviceId;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

use super::admission::{Admission, PER_SIGNAL};
use super::client::Client;
use super::database::{Collection, Database, Latest, Target};
use super::query::{Cache, QueryError};

/// At most 32 batches can wait across all workers. Callers with a busy store
/// keep unsent data in the producer's existing allowance.
const WAITING: usize = 32;
/// Don't hold up the other sections of a diagnostic snapshot behind a slow disk.
const READ_WITHIN: Duration = Duration::from_millis(250);

pub struct Store {
    dir: Option<PathBuf>,
    admission: Mutex<Admission>,
    workers: Arc<Semaphore>,
    pub(super) reader: Arc<Semaphore>,
    pub(super) results: Mutex<Cache>,
    writer: Mutex<Option<mpsc::Sender<Job>>>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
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
    Write(Collection, OwnedSemaphorePermit, oneshot::Sender<()>),
    Read(Target, OwnedSemaphorePermit, oneshot::Sender<Option<Latest>>),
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

    pub async fn record(&self, collection: Collection) -> bool {
        let (reply, committed) = oneshot::channel();
        let Ok(slot) = self.workers.clone().try_acquire_owned() else { return false };
        if !self.submit(Job::Write(collection, slot, reply)) {
            return false;
        }
        committed.await.is_ok()
    }

    pub async fn latest(&self, target: Target) -> Option<Latest> {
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
        if let Some(sender) = writer.as_ref().filter(|s| !s.is_closed()) {
            return sender.try_send(job).is_ok();
        }
        // No database or thread for hubs with no telemetry.
        if matches!(job, Job::Read(..)) {
            return false;
        }
        let (send, receive) = mpsc::channel(WAITING + 3 * PER_SIGNAL);
        let dir = self.dir.clone();
        if std::thread::Builder::new().name("telemetry".into()).spawn(move || serve(dir.as_deref(), receive)).is_err() {
            return false;
        }
        *writer = Some(send.clone());
        send.try_send(job).is_ok()
    }
}

fn serve(dir: Option<&Path>, mut jobs: mpsc::Receiver<Job>) {
    let mut database = None;
    let mut warned = false;
    while let Some(job) = jobs.blocking_recv() {
        if database.is_none() {
            database = Database::open(dir).ok();
        }
        if let Some(db) = &mut database {
            match job {
                Job::Connect(reply) => {
                    if !reply.is_closed()
                        && let Ok(reader) = db.connection.try_clone()
                    {
                        let _ = reply.send(reader);
                    }
                    continue;
                }
                Job::Client(access, batch, now, permit, reply) => {
                    if reply.is_closed() || !(access.registered)() {
                        continue;
                    }
                    if let Ok(receipt) = db.client(&access, &batch, now) {
                        drop(permit);
                        let _ = reply.send(receipt);
                        warned = false;
                        continue;
                    }
                    database = None;
                }
                Job::Write(collection, _slot, reply) if db.record(&collection).is_ok() => {
                    let _ = reply.send(());
                    warned = false;
                    continue;
                }
                Job::Read(target, _slot, reply) => {
                    if !reply.is_closed() {
                        let _ = reply.send(db.latest(&target).ok().flatten());
                    }
                    continue;
                }
                Job::Write(..) => database = None,
            }
        }
        if !warned {
            tracing::warn!(name: "telemetry.store_unavailable", "Couldn't save telemetry");
            warned = true;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_stalled_writer_leaves_memory_unknown_after_250_ms() {
    let (send, _unread) = mpsc::channel(1);
    let store = Store { writer: Mutex::new(Some(send)), ..Store::default() };
    let start = tokio::time::Instant::now();

    let result = tokio::time::timeout(Duration::from_secs(1), store.latest(super::tests::target())).await;

    assert_eq!(result.unwrap(), None);
    assert_eq!(start.elapsed(), Duration::from_millis(250));
}
