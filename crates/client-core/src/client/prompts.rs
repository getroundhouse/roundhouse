use protocol::client::chat_view::{ChatViewsClient, PromptRefusal, Saved, Timing};
use protocol::model::{AttachmentId, ClientMessageId, SessionId};
use protocol::prompt::Prompt;

use super::{ClientError, Connection};
use crate::refusals;

/// Why the hub didn't save what was asked of a chat, or why that isn't known.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    #[error(transparent)]
    Refused(#[from] PromptRefusal),
    #[error(transparent)]
    Failed(#[from] ClientError),
}

impl ChatError {
    /// `what` is what the person asked for, as [`refusals::couldnt`] takes it.
    pub fn couldnt(&self, what: &str) -> String {
        match self {
            Self::Refused(why) => refusals::couldnt_because(what, &why.to_string()),
            Self::Failed(error) => refusals::couldnt(what, error),
        }
    }
}

impl Connection {
    /// Each of its files has to have been added to the session. The reply says the hub saved it, not that an agent has
    /// it.
    pub(crate) fn submit(
        &self,
        session: &SessionId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Result<Saved, ChatError> {
        let asked = self.send(|api: ChatViewsClient| api.submit(session.clone(), id, prompt, timing));
        Ok(asked.wait().map_err(ClientError::from)??)
    }
}

#[cfg(any(test, feature = "testing"))]
mod testing {
    use protocol::model::Seq;
    use rrpc::Command;

    use super::{
        AttachmentId, ChatError, ChatViewsClient, ClientError, ClientMessageId, Connection, Prompt, PromptRefusal,
        Saved, SessionId, Timing,
    };

    impl Connection {
        /// For the model the chat has. Returns where the transcript has the prompt, which says nothing of whether an
        /// agent does.
        pub fn session_prompt(
            &self,
            session: &SessionId,
            text: &str,
            id: Option<ClientMessageId>,
        ) -> Result<Seq, ChatError> {
            self.session_prompt_with(session, id, Prompt::new(text))
        }

        /// Each file is added first with [`Connection::attachment_add`].
        pub fn session_prompt_with(
            &self,
            session: &SessionId,
            id: Option<ClientMessageId>,
            prompt: Prompt<AttachmentId>,
        ) -> Result<Seq, ChatError> {
            let id = id.unwrap_or_else(crate::client::new_message_id);
            match self.submit(session, id, self.choosing(session, prompt)?, Timing::Now)? {
                Saved::Sent { logged } => Ok(logged),
                Saved::Queued => Err(ClientError::Unexpected("queued a prompt to send now".into()).into()),
            }
        }

        pub fn session_queue(&self, session: &SessionId, id: ClientMessageId, text: &str) -> Result<(), ChatError> {
            match self.submit(session, id, self.choosing(session, Prompt::new(text))?, Timing::Later)? {
                Saved::Queued => Ok(()),
                sent @ Saved::Sent { .. } => Err(ClientError::Unexpected(format!("queued it as {sent:?}")).into()),
            }
        }

        fn choosing(
            &self,
            session: &SessionId,
            prompt: Prompt<AttachmentId>,
        ) -> Result<Prompt<AttachmentId>, ClientError> {
            if prompt.selection.is_some() {
                return Ok(prompt);
            }
            let chat = self.records()?.sessions.into_iter().find(|chat| chat.id == *session);
            Ok(chat.map_or(prompt.clone(), |chat| prompt.with_selection(chat.composer_selection())))
        }

        pub fn session_send_queued(&self, session: &SessionId, id: ClientMessageId) -> Result<(), ChatError> {
            self.ask_chat(|api| api.send_now(session.clone(), id))
        }

        /// Says the hub saved the Stop, not that the agent has ended.
        pub fn session_cancel(&self, session: &SessionId) -> Result<(), ChatError> {
            self.ask_chat(|api| api.stop(session.clone()))
        }

        fn ask_chat(
            &self,
            ask: impl FnOnce(ChatViewsClient) -> Command<Result<(), PromptRefusal>>,
        ) -> Result<(), ChatError> {
            Ok(self.send(ask).wait().map_err(ClientError::from)??)
        }
    }
}
