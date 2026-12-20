use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::updates::{Check, Reading, UpdateStatus};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{HubUpdate, ReleaseOffer, Rev, UpdateAttempt, WorkerTarget};
use providers::WorkerBinary;
use tokio::sync::{Mutex as AsyncMutex, watch};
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
    changed: watch::Sender<()>,
    source: OnceLock<Source>,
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

#[derive(Clone)]
pub(super) struct Found {
    status: UpdateStatus,
    /// The archive for the last successful reading. Only the hub needs it.
    archive: Option<Archive>,
}

impl Found {
    // Goes at client protocol 8. Clients on 6 read the offer separately.
    fn record(&self) -> Option<HubUpdate> {
        let (looked_at_ms, problem) = match &self.status.check {
            Check::NotManaged | Check::NotChecked => return None,
            Check::Checked(reading) => (reading.at_ms, None),
            Check::Failed { at_ms, reason, .. } => (*at_ms, Some(reason.clone())),
        };
        Some(HubUpdate { looked_at_ms, problem, attempt: self.status.attempt.clone(), rev: self.status.through })
    }
}

impl Updates {
    pub(crate) fn new() -> Self {
        Self {
            changing: AsyncMutex::new(()),
            found: Mutex::new(Found {
                status: UpdateStatus { check: Check::NotManaged, through: Rev::default(), attempt: None },
                archive: None,
            }),
            changed: watch::Sender::default(),
            source: OnceLock::new(),
            clients: super::by_itself::ClientsInUse::default(),
        }
    }

    pub(crate) fn current(&self) -> UpdateStatus {
        self.found.lock().status.clone()
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Only the source can tell whether several views opened separate subscriptions.
    #[cfg(test)]
    pub(crate) fn readers(&self) -> usize {
        self.changed.receiver_count()
    }

    pub(crate) async fn listed_with<T>(&self, list: impl Future<Output = T>) -> (T, Option<HubUpdate>) {
        let _changing = self.changing.lock().await;
        let listed = list.await;
        (listed, self.found.lock().record())
    }

    /// Only the first feed given is kept.
    /// Before any client is served, so none is told the hub doesn't update itself.
    pub(crate) fn read_from(&self, feed: UpdateFeed, running: &'static str, service_builds: PathBuf) {
        if self.source.set(Source { feed, running, service_builds }).is_ok() {
            self.found.lock().status.check = Check::NotChecked;
        }
    }

    /// A hub that reads the update feed updates itself, unless someone turned that off.
    pub(crate) fn updates_itself(&self) -> bool {
        self.source.get().is_some()
    }

    pub(super) fn source(&self) -> Option<&Source> {
        self.source.get()
    }

    pub(super) fn failed_to_update_to(&self, version: &str) -> bool {
        matches!(&self.found.lock().status.attempt, Some(UpdateAttempt::Failed { to, .. }) if to == version)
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
        let targets = self.providers().machine_targets().await;
        let files = self.providers().workers().files.clone();
        let source = source.clone();
        let read = tokio::task::spawn_blocking(move || source.newest_update(oldest, retry_after, &targets, &files))
            .await
            .unwrap_or_else(|e| Err(format!("reading the update feed stopped: {e}")));
        let at_ms = self.now_ms();
        self.release_offered(&read, at_ms).await;
        let recorded = self
            .change_update(|found| {
                found.read(read, at_ms);
                Ok(())
            })
            .await;
        if let Err(e) = recorded {
            warn!(name: "update.unrecorded", error = e.message, "Couldn't record what the update feed says");
        }
        self.updates.clients.look_again();
    }

    /// Clients on 6 and update admission read this observation independently.
    async fn release_offered(&self, read: &Result<Option<(String, Archive)>, String>, at_ms: i64) {
        match read {
            Ok(newer) => {
                let offered = ReleaseOffer { version: newer.as_ref().map(|(version, _)| version.clone()) };
                if self.observation_kept_by::<ReleaseOffered>((), Keeper::Hub).await.result().is_ok() {
                    self.observation_read::<ReleaseOffered>((), offered, at_ms).await;
                }
            }
            Err(_) => {
                self.observation_no_longer_kept_by::<ReleaseOffered>((), Keeper::Hub, at_ms).await;
            }
        }
    }

    /// `change` refuses by giving an error, which changes nothing.
    pub(super) async fn change_update<T>(
        &self,
        change: impl FnOnce(&mut Found) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let _changing = self.updates.changing.lock().await;
        let mut next = self.updates.found.lock().clone();
        let outcome = change(&mut next)?;
        if next.status == self.updates.found.lock().status {
            // A replacement archive for the same reading changes no public field.
            *self.updates.found.lock() = next;
            return Ok(outcome);
        }
        next.status.through = self.blocking(Store::next_rev).await?;
        let record = next.record();
        *self.updates.found.lock() = next;
        self.updates.changed.send_replace(());
        if let Some(record) = record {
            self.notify(HubNotice::HubUpdate(record));
        }
        Ok(outcome)
    }

    #[cfg(any(test, feature = "testing"))]
    pub async fn seed_hub_update(&self, update: HubUpdate) -> Result<(), ApiError> {
        self.change_update(|now| {
            let at_ms = update.looked_at_ms;
            now.status.check = if let Some(reason) = update.problem {
                Check::Failed { at_ms, reason, previous: now.status.check.last_reading().cloned() }
            } else {
                let version = self.observations.value_of::<ReleaseOffered>(&()).and_then(|o| o.version);
                Check::Checked(Reading { at_ms, version })
            };
            now.archive = None;
            now.status.attempt = update.attempt;
            Ok(())
        })
        .await
    }
}

/// `UnderWay` is what a request sent again after its reply was lost finds.
pub(super) enum Starting {
    Starts { version: String, archive: Archive },
    UnderWay,
}

impl Found {
    fn read(&mut self, read: Result<Option<(String, Archive)>, String>, at_ms: i64) {
        self.status.check = match read {
            Ok(newer) => {
                let (version, archive) = newer.unzip();
                self.archive = archive;
                Check::Checked(Reading { at_ms, version })
            }
            Err(reason) => {
                warn!(name: "update.feed_unread", error = reason, "Couldn't read the update feed");
                Check::Failed { at_ms, reason, previous: self.status.check.last_reading().cloned() }
            }
        };
    }

    pub(super) fn start_updating(
        &mut self,
        version: &str,
        offered: Option<&ReleaseOffer>,
    ) -> Result<Starting, ApiError> {
        let refused = |why: String| ApiError::new(ErrorCode::Conflict, why);
        match &self.status.attempt {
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
        let Some(archive) = self.archive.clone().filter(|_| self.status.check.offered() == Some(found)) else {
            return Err(refused("the hub is still taking in what the update feed offers".to_owned()));
        };
        self.status.attempt = Some(UpdateAttempt::UnderWay { to: found.to_owned() });
        Ok(Starting::Starts { version: found.to_owned(), archive })
    }

    pub(super) fn failed(&mut self, why: String) {
        warn!(name: "update.failed", error = why, "Couldn't update the hub");
        if let Some(UpdateAttempt::UnderWay { to }) = self.status.attempt.take() {
            self.status.attempt = Some(UpdateAttempt::Failed { to, why });
        }
    }
}
