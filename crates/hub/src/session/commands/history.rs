use protocol::capability::conversation::Start;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{InteractionMode, RunId};
use protocol::worker::RecentHistory;

use super::super::LiveSession;
use super::super::chat_settings::ChatSettings;
use super::super::execution::AgentConversation;
use crate::hub::Hub;
use crate::worker_link::WorkerLinkId;

impl LiveSession {
    pub(super) async fn starting_with(&self, hub: &Hub) -> Result<(Start, ChatSettings, InteractionMode), ApiError> {
        let (conversation, settings, interaction) = {
            let state = self.state.lock();
            (state.execution.conversation.clone(), state.execution.settings.clone(), state.interaction.mode())
        };
        let start = self.conversation_start(hub, conversation).await?;
        Ok((start, settings, interaction))
    }

    async fn conversation_start(&self, hub: &Hub, current: AgentConversation) -> Result<Start, ApiError> {
        let id = self.id.clone();
        let history = hub.blocking(move |store| store.pending_history(&id)).await?;
        let conversation = if current.opened
            && let Some(conversation) = current.id
        {
            if history.is_empty() {
                return Ok(Start::Resume { conversation });
            }
            hub.fresh_conversation_id(current.agent)?
        } else {
            current.id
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
        if !self.runs_on(link, run) {
            return Err(ApiError::new(ErrorCode::Conflict, "the chat is no longer on this run"));
        }
        let id = self.id.clone();
        let items = hub.blocking(move |store| store.history_through(&id, None)).await?;
        Ok(RecentHistory { items })
    }
}
