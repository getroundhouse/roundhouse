use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{HubUpdate, ReleaseOffer, Rev, UpdateAttempt, WorkerTarget};
use providers::WorkerBinary;
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::MissedTickBehavior;
use tracing::{info, warn};
use update_feed::Archive;

use super::reading::{UpdateFeed, read};
use crate::hub::Hub;
use crate::hub::observations::{Keeper, ReleaseOffered};
use crate::store::Store;

/// How long the hub waits to read a feed again whose signature didn't match, as one being published can be, as the
/// app waits.
const RETRY_AFTER: Duration = Duration::from_secs(5);

pub(crate) struct Updates {
    /// Held while what was found changes and takes its revision, and while every record is listed, so a list of
    /// records has what was found as of the revision it takes in.
    changing: AsyncMutex<()>,
    found: Mutex<Found>,
    source: OnceLock<Source>,
    /// Whether the hub reads the update feed, so it updates itself, which a client may turn off.
    reads_feed: AtomicBool,
    pub(crate) clients: super::by_itself::ClientsInUse,
}

#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub(super) feed: UpdateFeed,
    pub(super) running: &'static str,
    /// Where the hub's service keeps its builds, beside which an update is downloaded.
    pub(super) service_builds: PathBuf,
}

impl Source {
    /// The newest release the hub can update to that published a worker for each of `targets` a machine would fetch
    /// one for, since a platform doesn't publish every release, and a machine's worker is its hub's own build. A
    /// release that's still being published for one of them is found by a later look.
    fn newest_update(
        &self,
        oldest: u32,
        retry_after: Duration,
        targets: &[WorkerTarget],
        files: &[WorkerBinary],
    ) -> Result<Option<(String, Archive)>, String> {
        let read = read(&self.feed, retry_after).map_err(|e| e.to_string())?;
        let hubs = self.feed.hubs();
        for (version, archive) in read.hub_updates(self.running, oldest).map_err(|e| e.to_string())? {
            match hubs.lacking(version, targets, files).map_err(|e| e.to_string())? {
                None => return Ok(Some((version.to_owned(), archive.clone()))),
                Some(target) => info!(
                    name: "update.passed_over",
                    version,
                    %target,
                    "Passing over a release that published no worker for a kind of machine a provider makes"
                ),
            }
        }
        Ok(None)
    }
}

#[derive(Default)]
struct Found {
    look: Option<Look>,
    attempt: Option<UpdateAttempt>,
    rev: Rev,
}

struct Look {
    /// `None` when no newer release is one the hub can update to.
    archive: Option<(String, Archive)>,
    looked_at_ms: i64,
    /// Why the read failed, which left `archive` as the read before found it.
    problem: Option<String>,
}

impl Found {
    fn record(&self) -> Option<HubUpdate> {
        let look = self.look.as_ref()?;
        Some(HubUpdate {
            looked_at_ms: look.looked_at_ms,
            problem: look.problem.clone(),
            attempt: self.attempt.clone(),
            rev: self.rev,
        })
    }
}

impl Updates {
    pub(crate) fn new() -> Self {
        Self {
            changing: AsyncMutex::new(()),
            found: Mutex::default(),
            source: OnceLock::new(),
            reads_feed: AtomicBool::new(false),
            clients: super::by_itself::ClientsInUse::default(),
        }
    }

    pub(crate) async fn listed_with<T>(&self, list: impl Future<Output = T>) -> (T, Option<HubUpdate>) {
        let _changing = self.changing.lock().await;
        let listed = list.await;
        (listed, self.found.lock().record())
    }

    /// Only the first feed given is kept.
    /// Before any client is served, so none is told the hub doesn't update itself.
    pub(crate) fn read_from(&self, feed: UpdateFeed, running: &'static str, service_builds: PathBuf) {
        let _ = self.source.set(Source { feed, running, service_builds });
        self.reads_feed.store(true, Ordering::Relaxed);
    }

    pub(crate) fn updates_itself(&self) -> bool {
        self.reads_feed.load(Ordering::Relaxed)
    }

    pub(super) fn source(&self) -> Option<&Source> {
        self.source.get()
    }

    pub(super) fn failed_to_update_to(&self, version: &str) -> bool {
        matches!(&self.found.lock().attempt, Some(UpdateAttempt::Failed { to, .. }) if to == version)
    }
}

impl Hub {
    pub(crate) async fn look_for_updates(self: Arc<Self>) {
        let Some(source) = self.updates.source().cloned() else { return };
        let mut every = tokio::time::interval(self.timers.look_for_updates_every);
        // Tokio's timers don't count the time a machine sleeps, so a hub that slept reads it 10 minutes after it woke.
        every.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            self.look_for_update(&source, RETRY_AFTER).await;
        }
    }

    pub(crate) async fn look_for_update(&self, source: &Source, retry_after: Duration) {
        let (_, oldest) = self.workers_running();
        // Asked of the providers each time, since the first look can come before any has said which machines it makes.
        let targets = self.providers.machine_targets().await;
        let files = self.providers.workers().files.clone();
        let source = source.clone();
        let read = tokio::task::spawn_blocking(move || source.newest_update(oldest, retry_after, &targets, &files))
            .await
            .unwrap_or_else(|e| Err(format!("reading the update feed stopped: {e}")));
        self.release_offered(&read).await;
        let recorded = self
            .change_update(|found| {
                found.read(read, self.now_ms());
                Ok(())
            })
            .await;
        if let Err(e) = recorded {
            warn!(name: "update.unrecorded", error = e.message, "Couldn't record what the update feed says");
        }
        self.updates.clients.look_again();
    }

    /// Keeps which release the feed offers, or lets go of it if the feed couldn't be read. It's called before the
    /// record says the read, so the record's copy holds what the read found.
    async fn release_offered(&self, read: &Result<Option<(String, Archive)>, String>) {
        match read {
            Ok(newer) => {
                let offered = ReleaseOffer { version: newer.as_ref().map(|(version, _)| version.clone()) };
                if self.observation_kept_by::<ReleaseOffered>((), Keeper::Hub).await.result().is_ok() {
                    self.observation_read::<ReleaseOffered>((), offered, self.now_ms()).await;
                }
            }
            Err(_) => {
                self.observation_no_longer_kept_by::<ReleaseOffered>((), Keeper::Hub, self.now_ms()).await;
            }
        }
    }

    /// `change` refuses by giving an error, which changes nothing.
    pub(super) async fn change_update<T>(
        &self,
        change: impl FnOnce(&mut FoundNow<'_>) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let _changing = self.updates.changing.lock().await;
        let rev = self.blocking(Store::next_rev).await?;
        let (outcome, record) = {
            let mut found = self.updates.found.lock();
            let outcome = change(&mut FoundNow { found: &mut found })?;
            found.rev = rev;
            (outcome, found.record())
        };
        // There's none to tell of only before the hub has read the feed, when no update can have started.
        if let Some(record) = record {
            self.notify(HubNotice::HubUpdate(record));
        }
        Ok(outcome)
    }

    /// As a hub that reads the update feed does, for a test of a client, which can't give it one.
    #[cfg(any(test, feature = "testing"))]
    pub fn says_it_updates_itself(&self) {
        self.updates.reads_feed.store(true, Ordering::Relaxed);
    }

    #[cfg(any(test, feature = "testing"))]
    pub async fn seed_hub_update(&self, update: HubUpdate) -> Result<(), ApiError> {
        self.change_update(|now| {
            now.found.look = Some(Look { archive: None, looked_at_ms: update.looked_at_ms, problem: update.problem });
            now.found.attempt = update.attempt;
            Ok(())
        })
        .await
    }
}

pub(super) struct FoundNow<'a> {
    found: &'a mut Found,
}

/// `UnderWay` is what a request sent again after its reply was lost finds.
pub(super) enum Starting {
    Starts { version: String, archive: Archive },
    UnderWay,
}

impl FoundNow<'_> {
    fn read(&mut self, read: Result<Option<(String, Archive)>, String>, looked_at_ms: i64) {
        let before = self.found.look.take().and_then(|look| look.archive);
        let (archive, problem) = match read {
            Ok(newer) => (newer, None),
            Err(problem) => {
                warn!(name: "update.feed_unread", error = problem, "Couldn't read the update feed");
                (before, Some(problem))
            }
        };
        self.found.look = Some(Look { archive, looked_at_ms, problem });
    }

    pub(super) fn start_updating(
        &mut self,
        version: &str,
        offered: Option<&ReleaseOffer>,
    ) -> Result<Starting, ApiError> {
        let refused = |why: String| ApiError::new(ErrorCode::Conflict, why);
        match &self.found.attempt {
            Some(UpdateAttempt::UnderWay { to }) if to == version => return Ok(Starting::UnderWay),
            Some(UpdateAttempt::UnderWay { to }) => {
                return Err(refused(format!("the hub is already updating to {to}")));
            }
            Some(UpdateAttempt::Failed { .. } | UpdateAttempt::Unknown) | None => {}
        }
        let found = match offered.map(|offered| offered.version.as_deref()) {
            None => return Err(refused("the hub hasn't read the update feed yet".to_owned())),
            Some(None) => {
                return Err(refused(format!("the hub has found no newer release it can update to, such as {version}")));
            }
            Some(Some(found)) if found != version => {
                return Err(refused(format!("the hub would update to {found}, not {version}")));
            }
            Some(Some(found)) => found,
        };
        // Kept just after the release it's of, as the read that found both is recorded.
        let of_it = self.found.look.as_ref().and_then(|look| look.archive.clone()).filter(|(of, _)| of == found);
        let Some((found, archive)) = of_it else {
            return Err(refused("the hub is still taking in what the update feed offers".to_owned()));
        };
        self.found.attempt = Some(UpdateAttempt::UnderWay { to: found.clone() });
        Ok(Starting::Starts { version: found, archive })
    }

    pub(super) fn failed(&mut self, why: String) {
        warn!(name: "update.failed", error = why, "Couldn't update the hub");
        if let Some(UpdateAttempt::UnderWay { to }) = self.found.attempt.take() {
            self.found.attempt = Some(UpdateAttempt::Failed { to, why });
        }
    }
}
