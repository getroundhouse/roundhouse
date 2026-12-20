use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::WorkspaceId;
use tokio::sync::OwnedMutexGuard;

use crate::hub::tellings::Tellings;
use crate::worker_link::WorkerLinkId;

/// Tellings go one at a time, with at most one waiting for its turn, so what's told last is what's so once followers
/// stop coming and going. A workspace with nothing to keep has no entry.
#[derive(Default)]
pub(crate) struct Watches(Mutex<HashMap<WorkspaceId, Entry>>);

type Entry = Arc<Tellings<Option<Told>>>;

pub(super) struct Asked(Entry);

/// `None` in its place says the worker watches nothing, as one just taken on or gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) link: WorkerLinkId,
    /// What it was told to watch against, so a workspace whose base changes is told again.
    pub(super) base_ref: Option<String>,
    pub(super) answer: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Watching,
    /// The worker doesn't know the request, as one from before it doesn't, so it's asked no more.
    Refused,
    /// Not in time. It may be watching all the same, so it's asked again while the workspace is followed, and told to
    /// stop once it isn't.
    Late,
}

impl Watches {
    pub(super) async fn turn(&self, id: &WorkspaceId) -> Turn<'_> {
        let entry = self.0.lock().entry(id.clone()).or_default().clone();
        self.turn_of(id, entry).await
    }

    /// `None` if a telling is waiting for its turn already, which tells what this would.
    pub(super) fn asked(&self, id: &WorkspaceId) -> Option<Asked> {
        let mut map = self.0.lock();
        let entry = map.entry(id.clone()).or_default();
        entry.asked().then(|| Asked(entry.clone()))
    }

    pub(super) async fn asked_turn(&self, id: &WorkspaceId, asked: Asked) -> Turn<'_> {
        self.turn_of(id, asked.0).await
    }

    async fn turn_of(&self, id: &WorkspaceId, entry: Entry) -> Turn<'_> {
        let told = entry.turn().await;
        Turn { watches: self, id: id.clone(), entry, told }
    }

    #[cfg(test)]
    pub(super) fn kept(&self) -> usize {
        self.0.lock().len()
    }
}

pub(super) struct Turn<'a> {
    watches: &'a Watches,
    id: WorkspaceId,
    entry: Entry,
    told: OwnedMutexGuard<Option<Told>>,
}

impl Deref for Turn<'_> {
    type Target = Option<Told>;

    fn deref(&self) -> &Self::Target {
        &self.told
    }
}

impl DerefMut for Turn<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.told
    }
}

impl Drop for Turn<'_> {
    /// Drops the workspace's entry if its worker watches nothing and no other turn is waiting for it. Taking a turn, or
    /// asking for one, clones the entry under the map's lock, which this holds, so none can be waiting unseen.
    fn drop(&mut self) {
        if self.told.is_some() {
            return;
        }
        let mut map = self.watches.0.lock();
        // One reference is the map's and the other this turn's.
        if Arc::strong_count(&self.entry) == 2 {
            map.remove(&self.id);
        }
    }
}
