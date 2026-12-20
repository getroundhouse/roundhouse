use std::sync::Arc;

use tracing::warn;

use super::super::Hub;

impl Hub {
    /// Reads the transcripts ahead of the searches, as the hub starts and again each time a deletion empties what was
    /// read. A pass that fails is left until the next, since a search reads what it's missing either way.
    pub(crate) async fn keep_search_warm(self: Arc<Self>) {
        let Ok(mut emptied) = self.blocking(|store| Ok(store.search_emptied())).await else { return };
        loop {
            // Dropped with this task, which ends the pass at its next batch.
            let wanted = Arc::new(());
            let held = Arc::downgrade(&wanted);
            let read = self.blocking(move |store| store.warm_search(&|| held.strong_count() > 0)).await;
            if let Err(error) = read {
                warn!(name: "search.unwarmed", error = error.message, "Couldn't read the transcripts ahead of a search");
            }
            if emptied.changed().await.is_err() {
                return;
            }
        }
    }
}
