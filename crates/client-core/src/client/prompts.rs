use protocol::client::prompts::{PromptRefusal, PromptsClient, Saved, Timing};
use protocol::model::{AttachmentId, ChatId, ClientMessageId};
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
    /// Each of its files has to have been added to the chat. The reply says the hub saved it, not that an agent has
    /// it.
    pub(crate) fn submit(
        &self,
        chat: &ChatId,
        id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        timing: Timing,
    ) -> Result<Saved, ChatError> {
        let asked = self.send(|api: PromptsClient| api.submit(chat.clone(), id, prompt, timing));
        Ok(asked.wait().map_err(ClientError::from)??)
    }
}

#[cfg(any(test, feature = "testing"))]
mod testing {
    use protocol::model::Seq;
    use rrpc::Command;

    use super::{
        AttachmentId, ChatError, ChatId, ClientError, ClientMessageId, Connection, Prompt, PromptRefusal,
        PromptsClient, Saved, Timing,
    };

    impl Connection {
        /// For the model the chat has. Returns where the transcript has the prompt, which says nothing of whether an
        /// agent does.
        pub fn chat_prompt(&self, chat: &ChatId, text: &str, id: Option<ClientMessageId>) -> Result<Seq, ChatError> {
            self.chat_prompt_with(chat, id, Prompt::new(text))
        }

        /// Each file is added first with [`Connection::attachment_add`].
        pub fn chat_prompt_with(
            &self,
            chat: &ChatId,
            id: Option<ClientMessageId>,
            prompt: Prompt<AttachmentId>,
        ) -> Result<Seq, ChatError> {
            let id = id.unwrap_or_else(crate::client::new_message_id);
            match self.submit(chat, id, self.choosing(chat, prompt)?, Timing::Now)? {
                Saved::Sent { logged } => Ok(logged),
                Saved::Queued => Err(ClientError::Unexpected("queued a prompt to send now".into()).into()),
            }
        }

        pub fn chat_queue(&self, chat: &ChatId, id: ClientMessageId, text: &str) -> Result<(), ChatError> {
            match self.submit(chat, id, self.choosing(chat, Prompt::new(text))?, Timing::Later)? {
                Saved::Queued => Ok(()),
                sent @ Saved::Sent { .. } => Err(ClientError::Unexpected(format!("queued it as {sent:?}")).into()),
            }
        }

        fn choosing(&self, chat: &ChatId, prompt: Prompt<AttachmentId>) -> Result<Prompt<AttachmentId>, ClientError> {
            if prompt.selection.is_some() {
                return Ok(prompt);
            }
            let chat = self.snapshot(|api: protocol::client::chat_controls::ChatControlsClient| {
                api.state(chat.clone()).snapshot()
            })?;
            Ok(prompt.with_selection(chat.composer_selection()))
        }

        pub fn chat_send_queued(&self, chat: &ChatId, id: ClientMessageId) -> Result<(), ChatError> {
            self.ask_chat(|api| api.send_now(chat.clone(), id))
        }

        /// Says the hub saved the Stop, not that the agent has ended.
        pub fn chat_cancel(&self, chat: &ChatId) -> Result<(), ChatError> {
            Ok(self
                .send(|api: protocol::client::chat_controls::ChatControlsClient| api.stop(chat.clone()))
                .wait()
                .map_err(ClientError::from)??)
        }

        fn ask_chat(
            &self,
            ask: impl FnOnce(PromptsClient) -> Command<Result<(), PromptRefusal>>,
        ) -> Result<(), ChatError> {
            Ok(self.send(ask).wait().map_err(ClientError::from)??)
        }
    }
}
