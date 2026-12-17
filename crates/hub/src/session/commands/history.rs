use protocol::capability::conversation::Start;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentSessionId, RunId};
use protocol::worker::RecentHistory;

use super::super::{AgentRun, LiveSession};
use crate::hub::Hub;
use crate::worker_link::WorkerLinkId;

impl LiveSession {
    pub(super) async fn conversation_start(
        &self,
        hub: &Hub,
        resume: bool,
        conversation: Option<AgentSessionId>,
    ) -> Result<Start, ApiError> {
        let id = self.id.clone();
        let history = hub.blocking(move |store| store.pending_history(&id)).await?;
        let conversation = if resume && let Some(conversation) = conversation {
            if history.is_empty() {
                return Ok(Start::Resume { conversation });
            }
            hub.fresh_conversation_id(self.agent())?
        } else {
            conversation
        };
        if history.is_empty() { Ok(Start::New { conversation }) } else { Ok(Start::Handoff { conversation, history }) }
    }

    /// A run can ask while starting, before the worker has replied to the launch.
    pub(crate) async fn recover_history(
        &self,
        hub: &Hub,
        link: WorkerLinkId,
        run: RunId,
    ) -> Result<RecentHistory, ApiError> {
        let _in_order = self.recording.lock().await;
        if self.state.lock().agent != Some(AgentRun { link, run }) {
            return Err(ApiError::new(ErrorCode::Conflict, "the chat is no longer on this run"));
        }
        let id = self.id.clone();
        let items = hub.blocking(move |store| store.recent_history(&id)).await?;
        Ok(RecentHistory { items })
    }
}
