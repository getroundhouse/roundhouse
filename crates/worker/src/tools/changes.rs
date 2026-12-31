use protocol::worker::catalog::{Fingerprint, ToolCatalog};
use tokio::sync::{mpsc, watch};

use super::{Caller, Listing, Tools};

impl Tools {
    pub(crate) fn set_catalog(&self, next: Option<ToolCatalog>, connected: impl FnOnce() -> bool) {
        self.catalog.send_if_modified(|catalog| {
            // Check under the same lock so a closed connection can't overwrite its replacement's list.
            if *catalog == next || !connected() {
                return false;
            }
            *catalog = next;
            true
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(super) fingerprint: Fingerprint,
    pub(super) questions: bool,
}

impl Caller {
    pub(super) fn changes(&self, catalog: &watch::Sender<Option<ToolCatalog>>) -> Changes {
        let mut catalog = catalog.subscribe();
        // Also check on opening. The hub can change between tools/list and subscriptions/listen.
        catalog.mark_changed();
        Changes { listed: self.last_list.subscribe(), catalog, run: self.listings.clone() }
    }
}

pub(super) struct Changes {
    listed: watch::Receiver<Option<Seen>>,
    catalog: watch::Receiver<Option<ToolCatalog>>,
    run: mpsc::Sender<Listing>,
}

impl Changes {
    /// Either the catalog changes or a list from an earlier hub arrives late. A failed refresh
    /// leaves the run's list alone, so keep listening for the next catalog either way.
    pub(super) async fn next(&mut self) -> Option<()> {
        loop {
            tokio::select! {
                biased;
                () = self.run.closed() => return None,
                changed = self.catalog.changed() => changed.ok()?,
                listed = self.listed.changed() => listed.ok()?,
            }
            let catalog = *self.catalog.borrow_and_update();
            let seen = *self.listed.borrow_and_update();
            if let (Some(catalog), Some(seen)) = (catalog, seen)
                && catalog.for_run(seen.questions) != seen.fingerprint
            {
                return Some(());
            }
        }
    }
}
