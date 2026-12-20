use std::path::{Path, PathBuf};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::{mpsc, oneshot};

use super::database::{Collection, Database, Latest, Target};

/// At most 32 batches can wait across all workers. Callers with a busy store
/// keep unsent data in the producer's existing allowance.
const WAITING: usize = 32;
/// Don't hold up the other sections of a diagnostic snapshot behind a slow disk.
const READ_WITHIN: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(crate) struct Metrics {
    dir: Option<PathBuf>,
    writer: Mutex<Option<mpsc::Sender<Job>>>,
}

enum Job {
    Write(Collection, oneshot::Sender<()>),
    Read(Target, oneshot::Sender<Option<Latest>>),
}

impl Metrics {
    pub(crate) fn in_dir(data: &Path) -> Self {
        Self { dir: Some(data.join("telemetry")), ..Self::default() }
    }

    pub(crate) async fn record(&self, collection: Collection) -> bool {
        let (reply, committed) = oneshot::channel();
        if !self.submit(Job::Write(collection, reply)) {
            return false;
        }
        committed.await.is_ok()
    }

    pub(crate) async fn latest(&self, target: Target) -> Option<Latest> {
        let (reply, result) = oneshot::channel();
        if !self.submit(Job::Read(target, reply)) {
            return None;
        }
        tokio::time::timeout(READ_WITHIN, result).await.ok()?.ok()?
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
        let (send, receive) = mpsc::channel(WAITING);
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
                Job::Write(collection, reply) if db.record(&collection).is_ok() => {
                    let _ = reply.send(());
                    warned = false;
                    continue;
                }
                Job::Read(target, reply) => {
                    if !reply.is_closed() {
                        let _ = reply.send(db.latest(&target).ok().flatten());
                    }
                    continue;
                }
                Job::Write(..) => database = None,
            }
        }
        if !warned {
            tracing::warn!(name: "telemetry.store_unavailable", "Couldn't save worker measurements");
            warned = true;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_stalled_writer_leaves_memory_unknown_after_250_ms() {
    let (send, _unread) = mpsc::channel(1);
    let store = Metrics { writer: Mutex::new(Some(send)), ..Metrics::default() };
    let start = tokio::time::Instant::now();

    let result = tokio::time::timeout(Duration::from_secs(1), store.latest(super::tests::target())).await;

    assert_eq!(result.unwrap(), None);
    assert_eq!(start.elapsed(), Duration::from_millis(250));
}
