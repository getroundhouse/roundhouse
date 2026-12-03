use std::collections::HashMap;
use std::time::Duration;

use fetching::{FetchError, Fetcher};
use parking_lot::Mutex;
use protocol::Build;
use protocol::model::WorkerTarget;
use providers::{PublishedWorker, WorkerBinary};
use update_feed::{BadChecksum, BadRecord, HubRecord, UpdateFeedKey, hub_channel_for};

/// As a read of the update feed has.
const RECORD_TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than a record, which is a line, so a broken host can't fill memory.
const RECORD_LIMIT_BYTES: u64 = 64 * 1024;
const SIGNATURE_BYTES: u64 = 64;

/// Where releases publish their hubs, and the key that signs what's said of each.
#[derive(Clone, Debug)]
pub struct ReleasedHubs {
    pub base: String,
    pub key: UpdateFeedKey,
}

impl ReleasedHubs {
    pub fn published() -> Self {
        Self { base: update_feed::URL.to_owned(), key: update_feed::KEY }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum NoPublishedWorker {
    /// A platform doesn't publish every release, so the hub's own can have one that the target's lacks.
    #[error(
        "release {version} published no worker for {target}: {url}, the record of its archive, isn't there. A newer \
         release has one"
    )]
    NotPublished { version: &'static str, target: WorkerTarget, url: String },
    #[error("couldn't read what release {version} published for {target}: {why}")]
    Unread { version: &'static str, target: WorkerTarget, why: Box<FetchError> },
    #[error("{url} should say what release {version} published for {target}, and {why}")]
    Refused { url: String, version: &'static str, target: WorkerTarget, why: BadRecord },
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

    /// The published worker for each of `targets` that a release publishes one for, but those the hub holds one of
    /// `files` for, which someone gave it to use. Only a record that was read and checked is kept, so one that failed
    /// is read again the next time.
    pub(crate) async fn for_targets(
        &self,
        targets: &[WorkerTarget],
        files: &[WorkerBinary],
    ) -> Result<Vec<PublishedWorker>, NoPublishedWorker> {
        let Some((released, version)) = &self.release else { return Ok(Vec::new()) };
        let mut published = Vec::new();
        for target in targets {
            let Some(channel) = hub_channel_for(target.as_str()) else { continue };
            if files.iter().any(|file| file.target == *target) {
                continue;
            }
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
    version: &'static str,
    channel: &'static str,
    target: WorkerTarget,
) -> Result<PublishedWorker, NoPublishedWorker> {
    let record = HubRecord { version, channel };
    let base = released.base.trim_end_matches('/');
    let url = format!("{base}/{}", record.name());
    let fetcher = Fetcher::new(RECORD_TIMEOUT);
    let signed = fetcher
        .bytes(&url, RECORD_LIMIT_BYTES)
        .and_then(|said| Ok((said, fetcher.bytes(&format!("{url}.sig"), SIGNATURE_BYTES)?)));
    let (said, signature) = match signed {
        Ok(signed) => signed,
        Err(FetchError::Status { status: 404, .. }) => {
            return Err(NoPublishedWorker::NotPublished { version, target, url });
        }
        Err(why) => return Err(NoPublishedWorker::Unread { version, target, why: Box::new(why) }),
    };
    let archive = match record.read(&said, &signature, &released.key) {
        Ok(archive) => archive,
        Err(why) => return Err(NoPublishedWorker::Refused { url, version, target, why }),
    };
    let sha256 = archive.sha256_bytes()?.into();
    Ok(PublishedWorker { target, url: format!("{base}/{}", archive.file_name), sha256 })
}
