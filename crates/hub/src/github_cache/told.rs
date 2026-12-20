use tokio::sync::broadcast;

use super::kept::GithubCache;
use super::keys::{Facet, Item, Subject};

#[derive(Clone, Debug, Default)]
pub(crate) struct Told {
    /// Whether or not what it found changed.
    pub(crate) kept: Vec<Item>,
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
    pub(super) fn tell(&self, kept: Vec<Item>, forgotten: &[(Subject, Facet)]) {
        let forgotten: Vec<Item> = (forgotten.iter())
            .filter_map(|(subject, facet)| match (subject, facet) {
                (Subject::Item(item), Facet::Summary) => Some(item.clone()),
                _ => None,
            })
            .collect();
        if !kept.is_empty() || !forgotten.is_empty() {
            let _ = self.told.send(Told { kept, forgotten });
        }
    }
}
