use protocol::client::{ApiError, ErrorCode};
use protocol::worker::reads::{SearchTranscript, TranscriptMatches};

use crate::hub::Hub;

impl Hub {
    pub(in crate::hub::tools) async fn agent_search(
        &self,
        ask: SearchTranscript,
    ) -> Result<TranscriptMatches, ApiError> {
        let needle = ask.needle().map_err(|error| ApiError::new(ErrorCode::InvalidRequest, error.to_string()))?;
        if let Some(id) = &ask.chat {
            self.target_chat(id.clone()).await?;
        }
        if let Some(id) = &ask.workspace {
            self.target_workspace(id).await?;
        }
        self.blocking(move |store| store.search_transcript(&ask, &needle)).await
    }
}
