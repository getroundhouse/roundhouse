use protocol::client::{ApiError, ErrorCode, log};
use protocol::find::Needle;

use super::super::Hub;

fn needle(query: &str) -> Result<Needle, ApiError> {
    Needle::new(query).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))
}

impl Hub {
    pub(crate) async fn transcript_search(
        &self,
        ask: log::TranscriptSearch,
    ) -> Result<log::TranscriptGroups, ApiError> {
        let needle = needle(&ask.query)?;
        self.blocking(move |store| store.transcript_groups(&needle)).await
    }

    pub(crate) async fn transcript_preview(&self, ask: log::TranscriptPreview) -> Result<log::Preview, ApiError> {
        let needle = needle(&ask.query)?;
        self.blocking(move |store| store.transcript_preview(&ask, &needle)).await
    }
}
