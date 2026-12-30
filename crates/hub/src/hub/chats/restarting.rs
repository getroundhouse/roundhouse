//! Starting a chat's agent again, on the conversation it has or on a new one.

use std::sync::Arc;

use protocol::capability::conversation::HistoryFormat;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChatId, RunId, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use crate::hub::{Hub, new_id};
use crate::scheduling::{LetGo, Submission, Timing, Why};

impl Hub {
    /// The new run resumes the conversation with the current account, tool servers and CLI.
    pub(crate) async fn restart_agent(
        self: &Arc<Self>,
        id: ChatId,
        run: RunId,
        force: bool,
    ) -> Result<Option<(bool, u32)>, ApiError> {
        let chat = self.scheduler(&id).await?;
        match chat.let_go_of(run, force, Why::Restart).await? {
            LetGo::Interrupts { turn, background } => return Ok(Some((turn, background))),
            LetGo::Ended { .. } => chat.start_agent().await?,
            LetGo::NotRunning => {}
        }
        Ok(None)
    }

    pub(crate) async fn retry_fresh(self: &Arc<Self>, id: ChatId, reply: Seq) -> Result<(), ApiError> {
        let conflict = |why: &str| ApiError::new(ErrorCode::Conflict, why);
        let key = id.clone();
        let (record, retryable) = self.blocking(move |store| store.retry_target(&key, reply)).await?;
        if record.execution.as_ref().is_some_and(|work| !work.tasks.is_empty()) {
            return Err(conflict("wait for background work to finish"));
        }
        if record.queued > 0 {
            return Err(conflict("send or remove queued prompts first"));
        }
        let gone = "this failed request can no longer be retried";
        if !retryable {
            return Err(conflict(gone));
        }
        let support = &self.agent(record.agent)?.capabilities.conversation;
        if !matches!(support.handoff, Some(HistoryFormat::Messages | HistoryFormat::Text)) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't start with recent chat history"));
        }
        let conversation = hub_scheduling::new_conversation_id(support);
        let chat = self.scheduler(&id).await?;
        if let Some(run) = record.execution.and_then(|work| work.run)
            && run.capabilities.is_some()
        {
            chat.let_go_of(run.id, false, Why::FreshContext).await?;
        }
        let prompt = Submission::new(new_id().into(), Prompt::new("Continue"), PromptFrom::FreshContext, Timing::Now);
        let retried =
            chat.change(move |store, chat| store.retry_fresh(chat, reply, conversation.as_ref(), &prompt)).await?;
        if retried { Ok(()) } else { Err(conflict(gone)) }
    }
}
