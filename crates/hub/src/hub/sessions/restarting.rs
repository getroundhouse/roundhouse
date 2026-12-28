//! Starting a chat's agent again, on the conversation it has or on a new one.

use std::sync::Arc;

use protocol::capability::conversation::HistoryFormat;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{RunId, Seq, Session, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::hub::{Hub, new_id};
use crate::scheduling::{LetGo, Submission, Timing, Why};
use crate::store::{Schedule, Store};

impl Hub {
    /// The new run resumes the conversation, with the chat's account, its project's tool servers and the CLI that's
    /// installed, all as they are now. A `run` that has gone needs no restart.
    pub(crate) async fn session_restart_agent(
        self: &Arc<Self>,
        id: SessionId,
        run: RunId,
        force: bool,
    ) -> Result<Session, ApiError> {
        let chat = self.scheduled_session(&id).await?;
        if chat.let_go_of(run, force, Why::Restart).await? != LetGo::NotRunning {
            chat.start_agent().await?;
        }
        self.session_get(id).await
    }

    /// Asks the same agent to continue in a new conversation, for a request its old one keeps failing.
    pub(crate) async fn session_retry_fresh(self: &Arc<Self>, id: SessionId, reply: Seq) -> Result<(), ApiError> {
        let conflict = |why: &str| ApiError::new(ErrorCode::Conflict, why);
        let record = self.session_get(id.clone()).await?;
        if !record.background_tasks.is_empty() {
            return Err(conflict("wait for background work to finish"));
        }
        if !record.queued.is_empty() {
            return Err(conflict("send or remove queued prompts first"));
        }
        let gone = "this failed request can no longer be retried";
        if record.reply_seq != reply || record.retry.is_none() {
            return Err(conflict(gone));
        }
        let takes_history = self.agent(record.agent)?.capabilities.conversation.handoff;
        if !matches!(takes_history, Some(HistoryFormat::Messages | HistoryFormat::Text)) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent can't start with recent chat history"));
        }
        let conversation = self.new_conversation_id(record.agent, &new_id())?;
        let chat = self.scheduled_session(&id).await?;
        if let Some(run) = &record.agent_capabilities {
            chat.let_go_of(run.run, false, Why::FreshContext).await?;
        }
        let prompt = Submission::new(new_id().into(), Prompt::new("Continue"), PromptFrom::FreshContext, Timing::Now);
        let retry =
            move |store: &Store, chat: &mut Schedule| store.retry_fresh(chat, reply, conversation.as_ref(), &prompt);
        let retried = chat.change(retry).await?;
        if retried { Ok(()) } else { Err(conflict(gone)) }
    }
}
