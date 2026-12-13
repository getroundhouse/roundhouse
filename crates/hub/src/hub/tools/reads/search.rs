use protocol::client::{ApiError, ErrorCode};
use protocol::model::Session;
use protocol::worker::reads::{SearchTranscript, TranscriptMatches};

use crate::hub::Hub;

impl Hub {
    pub(in crate::hub::tools) async fn agent_search(
        &self,
        caller: &Session,
        ask: SearchTranscript,
    ) -> Result<TranscriptMatches, ApiError> {
        let needle = ask.needle().map_err(|error| ApiError::new(ErrorCode::InvalidRequest, error.to_string()))?;
        if let Some(id) = &ask.chat {
            self.target_chat(caller, id.clone()).await?;
        }
        if let Some(id) = &ask.workspace {
            self.project_target(&caller.workspace_id, id).await?;
        }
        let project = self.workspace(&caller.workspace_id).await?.project_id;
        self.blocking(move |store| store.search_transcript(&project, &ask, &needle)).await
    }
}
