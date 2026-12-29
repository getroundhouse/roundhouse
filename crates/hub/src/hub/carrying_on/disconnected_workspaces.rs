use std::collections::HashMap;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::{InstanceId, WorkspaceId};
use tokio::sync::Notify;
use tokio::time::Instant;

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
    instance_id: InstanceId,
    /// `None` until the provider's first answer. Nothing says the worker isn't gone until then, so a request for a
    /// worker waits rather than being refused.
    asked: Option<Instant>,
    cant_say: bool,
}

/// A worker's connection is how it talks to its hub, not proof that it's alive, so its workspace is waited for rather
/// than its worker replaced. Only in memory, since the next hub works it out again.
#[derive(Default)]
pub(crate) struct Disconnected {
    entries: Mutex<HashMap<WorkspaceId, Entry>>,
    changed: Notify,
}

impl Disconnected {
    /// Returns whether it newly is.
    pub(crate) fn mark(&self, id: &WorkspaceId, instance_id: &InstanceId) -> bool {
        self.mark_unless(id, instance_id, || false)
    }

    /// As its connection ends, unless the worker is already `connected` again, which is clear once it's taken up.
    pub(crate) fn mark_unless(
        &self,
        id: &WorkspaceId,
        instance_id: &InstanceId,
        connected: impl FnOnce() -> bool,
    ) -> bool {
        let mut entries = self.entries.lock();
        if entries.contains_key(id) || connected() {
            return false;
        }
        let instance_id = instance_id.clone();
        entries.insert(id.clone(), Entry { since: Instant::now(), instance_id, asked: None, cant_say: false });
        true
    }

    pub(crate) fn clear(&self, id: &WorkspaceId) {
        self.clear_if(id, || true);
    }

    /// Check under the same lock as `mark_unless`. A disconnect after this check starts a new wait.
    pub(super) fn clear_if(&self, id: &WorkspaceId, connected: impl FnOnce() -> bool) -> bool {
        let mut entries = self.entries.lock();
        if !connected() {
            return false;
        }
        entries.remove(id);
        drop(entries);
        self.changed.notify_waiters();
        true
    }

    /// Its instance has nothing left running on it.
    pub(crate) fn clear_on(&self, instance_id: &InstanceId) {
        self.entries.lock().retain(|_, entry| entry.instance_id != *instance_id);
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
            entry.cant_say |= matches!(how, Asked::CannotSay);
        }
        self.changed.notify_waiters();
    }

    pub(crate) async fn until_settled(&self, id: &WorkspaceId) {
        self.until(|entries| entries.get(id).is_none_or(|entry| entry.asked.is_some())).await;
    }

    pub(crate) async fn until_cleared(&self, id: &WorkspaceId) {
        self.until(|entries| !entries.contains_key(id)).await;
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
            changed.await;
        }
    }
}
