use std::collections::HashMap;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::{InstanceId, WorkspaceId};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::worker_link::WorkerLinkId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    LeftByEarlierHub,
    ConnectionDropped,
}

#[derive(Clone, Copy)]
pub(crate) enum Asked {
    Said,
    /// The provider can't say whether the worker is running, as most can't, so it isn't asked again.
    CannotSay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NextAsk {
    Now,
    In(Duration),
    Never,
}

/// A worker that has just died can still read as running for a moment, since the system lets go of its claim only as
/// the last of its threads exits.
const ASK_AT_LEAST_EVERY: Duration = Duration::from_millis(250);
/// Each ask costs a request to a provider that can be asked.
const ASK_AT_MOST_EVERY: Duration = Duration::from_secs(30);

struct Entry {
    since: Instant,
    cause: Cause,
    instance_id: InstanceId,
    /// Until the provider's first answer, nothing says the worker isn't gone, so a request for a worker waits rather
    /// than being refused.
    settled: bool,
    asked: Option<Instant>,
    cant_say: bool,
    dropped_again: bool,
    links: Vec<WorkerLinkId>,
    /// `None` for one the hub hasn't heard from, as one an earlier hub left that hasn't dialed.
    worker_reports: Option<bool>,
}

/// A worker's connection is how it talks to its hub, not proof that it's alive, so its workspace is waited for rather
/// than its worker replaced. Only in memory, since the next hub works it out again.
#[derive(Default)]
pub(crate) struct Disconnected {
    entries: Mutex<HashMap<WorkspaceId, Entry>>,
    changed: Notify,
    #[cfg(test)]
    waiters: AtomicUsize,
}

impl Disconnected {
    /// `settled` says its provider has been asked already and didn't say it's gone. Returns whether it newly is.
    pub(crate) fn mark(
        &self,
        id: &WorkspaceId,
        instance_id: &InstanceId,
        cause: Cause,
        settled: bool,
        dropped: Option<WorkerLinkId>,
    ) -> bool {
        let mut entries = self.entries.lock();
        if entries.contains_key(id) {
            return false;
        }
        let instance_id = instance_id.clone();
        let entry = Entry {
            since: Instant::now(),
            cause,
            instance_id,
            settled,
            asked: None,
            cant_say: false,
            dropped_again: false,
            links: dropped.into_iter().collect(),
            worker_reports: None,
        };
        entries.insert(id.clone(), entry);
        true
    }

    pub(crate) fn begin_attempt(&self, id: &WorkspaceId) {
        if let Some(entry) = self.entries.lock().get_mut(id) {
            entry.dropped_again = false;
        }
    }

    pub(crate) fn dropped_again(&self, id: &WorkspaceId, link: WorkerLinkId) {
        if let Some(entry) = self.entries.lock().get_mut(id) {
            entry.dropped_again = true;
            entry.links.push(link);
        }
    }

    pub(crate) fn dropped(&self, id: &WorkspaceId) -> bool {
        self.entries.lock().get(id).is_some_and(|entry| entry.cause == Cause::ConnectionDropped)
    }

    pub(crate) fn clear_unless_dropped_again(&self, id: &WorkspaceId) -> bool {
        let mut entries = self.entries.lock();
        if entries.get_mut(id).is_some_and(|entry| std::mem::take(&mut entry.dropped_again)) {
            return false;
        }
        entries.remove(id);
        self.changed.notify_waiters();
        true
    }

    pub(crate) fn worker_reports(&self, id: &WorkspaceId, reports: Option<bool>) {
        if let Some(entry) = self.entries.lock().get_mut(id) {
            entry.worker_reports = reports.or(entry.worker_reports);
        }
    }

    pub(crate) fn says_what_it_holds(&self, id: &WorkspaceId) -> Option<bool> {
        self.entries.lock().get(id).and_then(|entry| entry.worker_reports)
    }

    pub(crate) fn dropped_links(&self, id: &WorkspaceId) -> Vec<WorkerLinkId> {
        self.entries.lock().get(id).map_or_else(Vec::new, |entry| entry.links.clone())
    }

    pub(crate) fn clear(&self, id: &WorkspaceId) {
        self.entries.lock().remove(id);
        self.changed.notify_waiters();
    }

    pub(crate) fn contains(&self, id: &WorkspaceId) -> bool {
        self.entries.lock().contains_key(id)
    }

    pub(crate) fn ids(&self) -> Vec<WorkspaceId> {
        self.entries.lock().keys().cloned().collect()
    }

    pub(crate) fn next_ask(&self, instance_id: &InstanceId) -> Option<NextAsk> {
        let entries = self.entries.lock();
        let entry = entries.values().find(|entry| entry.instance_id == *instance_id)?;
        if entry.cant_say {
            return Some(NextAsk::Never);
        }
        let Some(last) = entry.asked else { return Some(NextAsk::Now) };
        let pace = (entry.since.elapsed() / 8).clamp(ASK_AT_LEAST_EVERY, ASK_AT_MOST_EVERY);
        let wait = pace.saturating_sub(last.elapsed());
        Some(if wait.is_zero() { NextAsk::Now } else { NextAsk::In(wait) })
    }

    pub(crate) fn asked(&self, instance_id: &InstanceId, how: Asked) {
        {
            let mut entries = self.entries.lock();
            let Some(entry) = entries.values_mut().find(|entry| entry.instance_id == *instance_id) else { return };
            entry.asked = Some(Instant::now());
            entry.settled = true;
            entry.cant_say |= matches!(how, Asked::CannotSay);
        }
        self.changed.notify_waiters();
    }

    pub(crate) async fn until_connected(&self, id: &WorkspaceId) {
        self.until(|entries| !entries.contains_key(id)).await;
    }

    pub(crate) async fn until_settled(&self, id: &WorkspaceId) {
        self.until(|entries| entries.get(id).is_none_or(|entry| entry.settled)).await;
    }

    #[cfg(test)]
    pub(crate) fn waiters(&self) -> usize {
        self.waiters.load(Ordering::SeqCst)
    }

    async fn until(&self, done: impl Fn(&HashMap<WorkspaceId, Entry>) -> bool) {
        loop {
            // Before looking, so a change in between is seen.
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if done(&self.entries.lock()) {
                return;
            }
            let waiter = Disconnected::note_waiter(self);
            changed.await;
            WaiterGuard::finish(waiter);
        }
    }

    #[cfg(test)]
    fn note_waiter(disconnected: &Self) -> WaiterGuard<'_> {
        disconnected.waiters.fetch_add(1, Ordering::SeqCst);
        WaiterGuard(disconnected)
    }

    #[cfg(not(test))]
    fn note_waiter(_disconnected: &Self) -> WaiterGuard {
        WaiterGuard
    }
}

#[cfg(test)]
struct WaiterGuard<'a>(&'a Disconnected);

#[cfg(test)]
impl WaiterGuard<'_> {
    fn finish(_guard: Self) {}
}

#[cfg(test)]
impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.waiters.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(not(test))]
struct WaiterGuard;

#[cfg(not(test))]
impl WaiterGuard {
    fn finish(_guard: Self) {}
}
