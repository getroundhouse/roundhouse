use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::updates::{Channel, Check, Reading, UpdateAttempt, UpdateOutcome, UpdateStatus};
use protocol::model::{Rev, WorkerTarget};
use providers::WorkerBinary;
use tokio::sync::{Semaphore, watch};
use tokio::time::MissedTickBehavior;
use tracing::{info, warn};
#[cfg(any(test, feature = "testing"))]
use update_feed::Archive;

use super::reading::{Download, UpdateFeed, read};
use crate::hub::Hub;
use crate::store::Preferences;

/// How long the hub waits to read a feed again whose signature didn't match, as one being published can be, as the
/// app waits.
const RETRY_AFTER: Duration = Duration::from_secs(5);

pub(crate) struct Updates {
    // An older periodic check mustn't finish after a manual check and replace its result.
    checking: tokio::sync::Mutex<()>,
    // A blocking fetch can outlive its channel. Leave room for the replacement but bound rapid switches.
    fetching: Arc<Semaphore>,
    #[cfg(any(test, feature = "testing"))]
    pub(crate) held_reads: watch::Sender<()>,
    found: Mutex<Found>,
    changed: watch::Sender<()>,
    switched: watch::Sender<()>,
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

struct Selection {
    ahead: bool,
    offer: Option<(String, Download)>,
}

impl Source {
    /// The newest release the hub can update to that published a worker for each of `targets` a machine would fetch
    /// one for, since a platform doesn't publish every release, and a machine's worker is its hub's own build. A
    /// release that's still being published for one of them is found by a later look.
    fn newest_update(
        &self,
        channel: Channel,
        oldest: u32,
        retry_after: Duration,
        targets: &[WorkerTarget],
        files: &[WorkerBinary],
    ) -> Result<Selection, String> {
        let read = read(&self.feed, channel, retry_after).map_err(|e| e.to_string())?;
        let hubs = self.feed.hubs();
        let layout = self.feed.sources.target(self.feed.target);
        for (version, archive) in read.hub_updates(self.running, oldest).map_err(|e| e.to_string())? {
            match hubs.lacking(version, targets, files).map_err(|e| e.to_string())? {
                None => {
                    let url = layout.hub(version, &archive.file_name).map_err(|e| e.to_string())?;
                    let offer = Some((version.to_owned(), Download { url, archive: archive.clone() }));
                    return Ok(Selection { ahead: false, offer });
                }
                Some(target) => info!(
                    name: "update.passed_over",
                    version,
                    %target,
                    "Passing over a release that published no worker for a kind of machine a provider makes"
                ),
            }
        }
        Ok(Selection { ahead: read.ahead(self.running), offer: None })
    }
}

pub(super) struct Found {
    automatic: bool,
    status: UpdateStatus,
    /// The archive for the last successful reading. Only the hub needs it.
    archive: Option<Download>,
}

impl Updates {
    pub(crate) fn new() -> Self {
        Self {
            checking: tokio::sync::Mutex::new(()),
            fetching: Arc::new(Semaphore::new(2)),
            #[cfg(any(test, feature = "testing"))]
            held_reads: watch::Sender::default(),
            found: Mutex::new(Found {
                automatic: false,
                status: UpdateStatus {
                    check: Check::NotManaged,
                    through: Rev::default(),
                    attempt: None,
                    channel: None,
                    ahead: None,
                },
                archive: None,
            }),
            changed: watch::Sender::default(),
            switched: watch::Sender::default(),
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

    pub(crate) fn configure(&self, saved: &Preferences) {
        self.change(|found| {
            found.automatic = saved.settings.auto_update == Some(true);
            if self.updates_itself() && found.status.channel != Some(saved.channel) {
                found.status.channel = Some(saved.channel);
                found.status.check = Check::NotChecked;
                found.status.ahead = None;
                found.archive = None;
                self.switched.send_replace(());
            }
        });
    }

    pub(super) fn change<T>(&self, change: impl FnOnce(&mut Found) -> T) -> T {
        let mut found = self.found.lock();
        let before = found.status.clone();
        let result = change(&mut found);
        if before != found.status {
            found.status.through = Rev::new(before.through.get() + 1);
            self.changed.send_replace(());
        }
        result
    }

    /// Only the first feed given is kept.
    /// Before any client is served, so none is told the hub doesn't update itself.
    pub(crate) fn read_from(&self, feed: UpdateFeed, running: &'static str, service_builds: PathBuf) {
        if self.source.set(Source { feed, running, service_builds }).is_ok() {
            let mut found = self.found.lock();
            found.status.check = Check::NotChecked;
            found.status.channel = Some(Channel::Stable);
        }
    }

    /// A hub that reads the update feed updates itself, unless someone turned that off.
    pub(crate) fn updates_itself(&self) -> bool {
        self.source.get().is_some()
    }

    pub(super) fn source(&self) -> Option<&Source> {
        self.source.get()
    }
}

impl Hub {
    pub(crate) async fn look_for_updates(self: Arc<Self>) {
        let Some(source) = self.updates.source() else { return };
        let mut switched = self.updates.switched.subscribe();
        let mut every = tokio::time::interval(self.timers.look_for_updates_every);
        // Tokio's timers don't count the time a machine sleeps, so a hub that slept reads it 10 minutes after it woke.
        every.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = every.tick() => {}
                _ = switched.changed() => {}
            }
            let _checking = self.updates.checking.lock().await;
            switched.mark_unchanged();
            self.look_for_update(source, RETRY_AFTER).await;
        }
    }

    pub(crate) async fn check_for_updates(&self) -> Option<()> {
        let source = self.updates.source()?;
        let _checking = self.updates.checking.lock().await;
        self.look_for_update(source, RETRY_AFTER).await;
        Some(())
    }

    /// Join an active download even if the periodic check is busy. Otherwise refresh before admission.
    pub(crate) async fn refresh_for_update(&self) -> Option<UpdateOutcome> {
        let source = self.updates.source()?;
        if let Some(updating) = self.updates.found.lock().under_way() {
            return Some(updating);
        }
        let _checking = self.updates.checking.lock().await;
        if let Some(updating) = self.updates.found.lock().under_way() {
            return Some(updating);
        }
        self.look_for_update(source, RETRY_AFTER).await;
        // A failed check keeps the last offer for display. Don't start that download on a fresh check.
        let found = self.updates.found.lock();
        if let Check::Failed { reason, .. } = &found.status.check {
            return Some(found.under_way().unwrap_or_else(|| UpdateOutcome::Unavailable { reason: reason.clone() }));
        }
        None
    }

    pub(crate) async fn look_for_update(&self, source: &Source, retry_after: Duration) {
        let mut switched = self.updates.switched.subscribe();
        let channel = self.updates.found.lock().status.channel.unwrap_or(Channel::Stable);
        let read = tokio::select! {
            _ = switched.changed() => return,
            result = self.read_update_feed(source, channel, retry_after) => result,
        };
        let at_ms = self.now_ms();
        self.updates.change(|found| {
            // A switch away and back between reading and publishing also invalidates the result.
            if let Ok(false) = switched.has_changed() {
                found.read(read, at_ms);
                self.updates.clients.look_again();
            }
        });
    }

    async fn read_update_feed(
        &self,
        source: &Source,
        channel: Channel,
        retry_after: Duration,
    ) -> Result<Selection, String> {
        let oldest = crate::versions::WORKERS.newest;
        // Ask each time. At the first check a provider may not yet have reported its machines.
        let targets = self.providers().machine_targets().await;
        let files = self.providers().workers().files.clone();
        let source = source.clone();
        let permit = self.updates.fetching.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            source.newest_update(channel, oldest, retry_after, &targets, &files)
        })
        .await
        .unwrap_or_else(|e| Err(format!("reading the update feed stopped: {e}")))
    }

    /// Signals when the CLI asks for update status and holds the reply until the receiver drops.
    #[cfg(any(test, feature = "testing"))]
    pub fn hold_update_status(&self) -> watch::Receiver<()> {
        self.updates.held_reads.subscribe()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn seed_hub_channel(&self, channel: Option<Channel>, ahead: bool) {
        self.updates.change(|now| {
            now.status.channel = channel;
            now.status.ahead = channel.map(|_| ahead);
        });
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn seed_hub_update(&self, check: Check, attempt: Option<UpdateAttempt>) {
        self.updates.change(|now| {
            now.status.check = check;
            // Exercise admission, then fail checksum validation before any network or placement work.
            now.archive = now.status.check.offered().map(|_| Download {
                url: String::new(),
                archive: Archive { file_name: "test.tar.gz".into(), size: 1, sha256: "invalid".into() },
            });
            now.status.attempt = attempt;
        });
    }
}

pub(super) enum Starting {
    Starts { version: String, archive: Download },
    Answer(UpdateOutcome),
}

impl Found {
    fn read(&mut self, read: Result<Selection, String>, at_ms: i64) {
        self.status.check = match read {
            Ok(Selection { ahead, offer }) => {
                self.status.ahead = Some(ahead);
                let (version, archive) = offer.unzip();
                self.archive = archive;
                Check::Checked(Reading { at_ms, version })
            }
            Err(reason) => {
                warn!(name: "update.feed_unread", error = reason, "Couldn't read the update feed");
                Check::Failed { at_ms, reason, previous: self.status.check.last_reading().cloned() }
            }
        };
    }

    fn under_way(&self) -> Option<UpdateOutcome> {
        if let Some(UpdateAttempt::UnderWay { to }) = &self.status.attempt {
            return Some(UpdateOutcome::Updating { to: to.clone() });
        }
        None
    }

    pub(super) fn latest(&mut self) -> Starting {
        if let Some(updating) = self.under_way() {
            return Starting::Answer(updating);
        }
        if let Some(version) = self.status.check.offered() {
            let Some(archive) = self.archive.clone() else {
                return Starting::Answer(UpdateOutcome::Unavailable {
                    reason: "the hub has no download for this release".into(),
                });
            };
            let version = version.to_owned();
            self.status.attempt = Some(UpdateAttempt::UnderWay { to: version.clone() });
            return Starting::Starts { version, archive };
        }
        Starting::Answer(match &self.status.check {
            Check::Checked(_) => UpdateOutcome::Current,
            Check::Failed { reason, .. } => UpdateOutcome::Unavailable { reason: reason.clone() },
            Check::NotChecked | Check::NotManaged => {
                UpdateOutcome::Unavailable { reason: "the hub hasn't read the update feed yet".into() }
            }
        })
    }

    pub(super) fn should_update(&self) -> bool {
        self.automatic
            && self.status.check.offered().is_some_and(
                |version| !matches!(&self.status.attempt, Some(UpdateAttempt::Failed { to, .. }) if to == version),
            )
    }

    pub(super) fn failed(&mut self, why: String) {
        warn!(name: "update.failed", error = why, "Couldn't update the hub");
        if let Some(UpdateAttempt::UnderWay { to }) = self.status.attempt.take() {
            self.status.attempt = Some(UpdateAttempt::Failed { to, why });
        }
    }
}
