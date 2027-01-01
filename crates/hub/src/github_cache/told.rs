use std::collections::HashSet;

use tokio::sync::broadcast;

use super::file::Row;
use super::kept::GithubCache;
use super::keys::{Facet, Item, StackOf, Subject};

#[derive(Default)]
pub(super) struct Update {
    pub(super) rows: Vec<Row>,
    pub(super) changed: HashSet<StackOf>,
    pub(super) told: Told,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Told {
    /// Whether or not what it found changed.
    pub(crate) kept: HashSet<Item>,
    /// A stack read can update a chip without refreshing its account's access or the rest of the PR.
    pub(crate) brief_changed: HashSet<Item>,
    pub(crate) stack_changed: HashSet<Item>,
    /// Forgotten since nothing had asked for them in [`KEPT_FOR`](super::kept::KEPT_FOR).
    pub(crate) forgotten: Vec<Item>,
}

/// Past that, a subscriber is told it missed some, and sends everything again.
pub(super) const KEPT_TOLD: usize = 64;

impl GithubCache {
    pub(crate) fn changes(&self) -> broadcast::Receiver<Told> {
        self.told.subscribe()
    }

    /// Tells subscribers which items were kept and forgotten, once both are recorded, so a subscriber that reads them
    /// finds them as told. Nobody may be listening.
    pub(super) fn tell(&self, mut told: Told, forgotten: &[(Subject, Facet)]) {
        told.forgotten = (forgotten.iter())
            .filter_map(|(subject, facet)| match (subject, facet) {
                (Subject::Item(item), Facet::Summary) if !told.kept.contains(item) => Some(item.clone()),
                _ => None,
            })
            .collect();
        if !told.kept.is_empty()
            || !told.forgotten.is_empty()
            || !told.brief_changed.is_empty()
            || !told.stack_changed.is_empty()
        {
            let _ = self.told.send(told);
        }
    }
}
