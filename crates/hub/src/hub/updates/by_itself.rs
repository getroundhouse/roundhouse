//! A hub installed as a service updates itself, unless someone turned that off, as soon as no client of it is in use,
//! as `docs/decisions/hub-updates-itself-while-no-client-is-in-use.md` says.

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::ErrorCode;
use tokio::sync::{Notify, watch};
use tracing::warn;

use super::updating::StartedBy;
use crate::hub::Hub;
use crate::hub::observations::ReleaseOffered;
use crate::store::Store;

/// How many of the hub's client connections are in use, and what wakes the hub to look again at whether to update.
#[derive(Default)]
pub(crate) struct ClientsInUse {
    count: Arc<watch::Sender<u32>>,
    /// A look at the feed, or the setting turned on.
    pub(super) look_again: Notify,
}

impl ClientsInUse {
    /// A connection is in use from the start, so one whose client never says otherwise holds the hub back.
    pub(crate) fn connection(&self) -> InUse {
        self.count.send_modify(|count| *count += 1);
        InUse { reports: Arc::new(ActivityReports { count: self.count.clone(), current: Mutex::new(Some(true)) }) }
    }

    pub(crate) fn none(&self) -> bool {
        *self.count.borrow() == 0
    }

    pub(crate) fn look_again(&self) {
        self.look_again.notify_one();
    }
}

/// One connection's part in [`ClientsInUse`], which comes off the count as the connection ends, however it ends.
pub(crate) struct InUse {
    pub(crate) reports: Arc<ActivityReports>,
}

/// A handler can outlive the connection. Serialize a report and its count change with retirement.
pub(crate) struct ActivityReports {
    count: Arc<watch::Sender<u32>>,
    current: Mutex<Option<bool>>,
}

impl ActivityReports {
    pub(crate) fn set(&self, in_use: bool) -> bool {
        let mut current = self.current.lock();
        let Some(previous) = current.as_mut() else { return false };
        if std::mem::replace(previous, in_use) != in_use {
            self.count.send_modify(|count| if in_use { *count += 1 } else { *count -= 1 });
        }
        true
    }
}

impl InUse {
    pub(crate) fn set(&self, in_use: bool) {
        self.reports.set(in_use);
    }

    /// As the connection stops reading, since what it was asked can hold it for a while after.
    pub(crate) fn end(&self) {
        if self.reports.current.lock().take() == Some(true) {
            self.reports.count.send_modify(|count| *count -= 1);
        }
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.end();
    }
}

impl Hub {
    /// Beside [`Hub::look_for_updates`], so it takes each release a look finds. It waits a while first, so an install
    /// that turns updating itself off is heard before the hub's first look could update it.
    pub(crate) async fn update_by_itself(self: Arc<Self>) {
        if self.updates.source().is_none() {
            return;
        }
        #[expect(clippy::disallowed_methods, reason = "the time an install has to turn updating itself off")]
        tokio::time::sleep(self.timers.update_by_itself_after).await;
        self.keep_updating_by_itself().await;
    }

    /// Looks whether to update each time a client's use changes, a look at the feed ends, or the setting's turned on.
    pub(super) async fn keep_updating_by_itself(self: Arc<Self>) {
        let mut count = self.updates.clients.count.subscribe();
        loop {
            self.update_if_unused().await;
            tokio::select! {
                changed = count.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                () = self.updates.clients.look_again.notified() => {}
            }
        }
    }

    /// A release whose update failed isn't tried again by itself, so a broken one isn't downloaded at every look. A
    /// client's `Update hub` tries it again, and a newer release is tried once a look finds it. The setting is read
    /// last, as the store can keep it waiting, so a look with nothing to update to ends at once.
    pub(super) async fn update_if_unused(self: &Arc<Self>) {
        if !self.updates.clients.none() {
            return;
        }
        let offered = self.observations.value_of::<ReleaseOffered>(&()).and_then(|offered| offered.version);
        let Some(version) = offered.filter(|version| !self.updates.failed_to_update_to(version)) else { return };
        match self.blocking(Store::hub_settings).await {
            Ok(settings) if settings.auto_update == Some(true) => {}
            Ok(_) => return,
            Err(e) => {
                warn!(name: "update.settings_unread", error = e.message, "Couldn't read whether the hub updates itself");
                return;
            }
        }
        match self.start_updating(version, StartedBy::Itself).await {
            Ok(()) => {}
            // Another update is under way, or the release changed as this looked, which the next look settles.
            Err(e) if e.code == ErrorCode::Conflict => {}
            Err(e) => warn!(name: "update.unstarted", error = e.message, "Couldn't update the hub by itself"),
        }
    }
}
