use std::collections::HashMap;
use std::time::Duration;

use fetching::{FetchError, Fetcher};
use parking_lot::Mutex;
use protocol::Build;
use protocol::model::WorkerTarget;
use providers::{PublishedWorker, WorkerBinary};
use update_feed::{BadChecksum, BadRecord, Document, HubRecord, UpdateFeedKey, hub_channel_for};

/// As a read of the update feed has.
const RECORD_TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than a record, which is a line, so a broken host can't fill memory.
const RECORD_LIMIT_BYTES: u64 = 64 * 1024;

/// Where releases publish their hubs, and the key that signs what's said of each.
#[derive(Clone, Debug)]
pub struct ReleasedHubs {
    pub sources: update_feed::Sources,
    pub key: UpdateFeedKey,
}

impl ReleasedHubs {
    pub fn published() -> Self {
        Self { sources: update_feed::Sources::published(), key: update_feed::KEY }
    }

    /// The first of `targets` that release `version` published no worker for, of those a hub holding `files` would
    /// have a machine fetch. Nothing it reads is kept, since it's asked of releases the hub isn't on.
    pub(crate) fn lacking(
        &self,
        version: &str,
        targets: &[WorkerTarget],
        files: &[WorkerBinary],
    ) -> Result<Option<WorkerTarget>, NoPublishedWorker> {
        for (target, channel) in fetched(targets, files) {
            match read(self, version, channel, target.clone()) {
                Ok(_) => {}
                Err(NoPublishedWorker::NotPublished { target, .. }) => return Ok(Some(target)),
                Err(why) => return Err(why),
            }
        }
        Ok(None)
    }
}

/// An explicitly configured worker file takes precedence over its target's published worker.
fn fetched<'a>(
    targets: &'a [WorkerTarget],
    files: &'a [WorkerBinary],
) -> impl Iterator<Item = (&'a WorkerTarget, &'static str)> {
    let named = |target: &WorkerTarget| files.iter().any(|file| file.target == *target);
    targets
        .iter()
        .filter(move |target| !named(target))
        .filter_map(|target| Some((target, hub_channel_for(target.as_str())?)))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum NoPublishedWorker {
    /// A platform doesn't publish every release, so the hub's platform can have one that the target's lacks.
    #[error("release {version} published no worker for {target} at {url}. A newer release may have one")]
    NotPublished { version: String, target: WorkerTarget, url: String },
    #[error("couldn't read what release {version} published for {target}: {why}")]
    Unread { version: String, target: WorkerTarget, why: Box<FetchError> },
    #[error("{url} should say what release {version} published for {target}, and {why}")]
    Refused { url: String, version: String, target: WorkerTarget, why: BadRecord },
    #[error(transparent)]
    Checksum(#[from] BadChecksum),
    #[error("reading what the release published stopped: {0}")]
    Stopped(#[from] tokio::task::JoinError),
}

pub(crate) struct PublishedWorkers {
    /// With the hub's version. `None` for a build that isn't a release, which nothing was published for.
    release: Option<(ReleasedHubs, &'static str)>,
    /// What each record read so far said. Neither a hub's version nor what was published for it changes while the hub
    /// runs, so a record is read once.
    read: Mutex<HashMap<WorkerTarget, PublishedWorker>>,
}

impl PublishedWorkers {
    pub(crate) fn none() -> Self {
        Self { release: None, read: Mutex::default() }
    }

    pub(crate) fn of_release(released: ReleasedHubs, version: &'static str) -> Self {
        Self { release: Some((released, version)), read: Mutex::default() }
    }

    /// A build of a commit has no version that a release published anything for, so it reads nothing.
    pub(crate) fn of_build(released: ReleasedHubs, build: Build) -> Self {
        if update_feed::is_release(build.version()) {
            Self::of_release(released, build.version())
        } else {
            Self::none()
        }
    }

    /// The published worker for each of `targets` a machine fetches its worker for. Only a record that was read and
    /// checked is kept, so one that failed is read again the next time.
    pub(crate) async fn for_targets(
        &self,
        targets: &[WorkerTarget],
        files: &[WorkerBinary],
    ) -> Result<Vec<PublishedWorker>, NoPublishedWorker> {
        let Some((released, version)) = &self.release else { return Ok(Vec::new()) };
        let mut published = Vec::new();
        for (target, channel) in fetched(targets, files) {
            let kept = self.read.lock().get(target).cloned();
            let worker = if let Some(worker) = kept {
                worker
            } else {
                let (released, version, target) = (released.clone(), *version, target.clone());
                let worker = tokio::task::spawn_blocking(move || read(&released, version, channel, target)).await??;
                self.read.lock().insert(worker.target.clone(), worker.clone());
                worker
            };
            published.push(worker);
        }
        Ok(published)
    }
}

/// Trusts a record only once its signature matches the feed's key, and it's the record of this release's archive.
fn read(
    released: &ReleasedHubs,
    version: &str,
    channel: &'static str,
    target: WorkerTarget,
) -> Result<PublishedWorker, NoPublishedWorker> {
    let record = HubRecord { version, channel };
    let fetcher = Fetcher::new(RECORD_TIMEOUT);
    let layout = released.sources.target(channel);
    let url = layout.record(version);
    let document = match Document::read(&fetcher, &url, RECORD_LIMIT_BYTES) {
        Ok(document) => document,
        // A private origin can return 403 for an unpublished build. A missing signature still fails the check.
        Err(FetchError::Status { status: 403 | 404, url: missing }) if missing == url => {
            return Err(NoPublishedWorker::NotPublished { version: version.to_owned(), target, url });
        }
        Err(why) => {
            return Err(NoPublishedWorker::Unread { version: version.to_owned(), target, why: Box::new(why) });
        }
    };
    let archive = match record.read(&document.bytes, &document.signature, &released.key) {
        Ok(update_feed::Archives { worker: Some(archive), .. }) => archive,
        Ok(_) => return Err(NoPublishedWorker::NotPublished { version: version.to_owned(), target, url }),
        Err(why) => return Err(NoPublishedWorker::Refused { url, version: version.to_owned(), target, why }),
    };
    let sha256 = archive.sha256_bytes()?.into();
    Ok(PublishedWorker { target, url: layout.worker(version), sha256 })
}
