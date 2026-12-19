use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, log};
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};
use tracing::warn;

use super::super::Hub;

fn parse(query: &str, mode: TranscriptMode) -> Result<TranscriptQuery, ApiError> {
    mode.parse(query).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))
}

impl Hub {
    pub(crate) async fn transcript_search(
        &self,
        ask: log::TranscriptSearch,
    ) -> Result<log::TranscriptGroups, ApiError> {
        // Goes at client protocol 8. Clients without filters expect literal matches.
        let mode = if ask.scope.is_some() { TranscriptMode::AllowTypos } else { TranscriptMode::Literal };
        let query = parse(&ask.query, mode)?;
        self.blocking(move |store| store.transcript_groups(&query, &ask.scope.unwrap_or_default())).await
    }

    pub(crate) async fn transcript_preview(&self, ask: log::TranscriptPreview) -> Result<log::Preview, ApiError> {
        let query = parse(&ask.query, ask.mode)?;
        self.blocking(move |store| store.transcript_preview(&ask, &query)).await
    }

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
