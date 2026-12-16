use protocol::client::{ApiError, ErrorCode, log};
use protocol::find::transcript::{TranscriptMode, TranscriptQuery};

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
}
