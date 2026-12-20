use protocol::client::{agent, queue};
use protocol::model::{AttachmentId, ClientMessageId, QueueDelivery, Seq, Session, SessionId};
use protocol::prompt::Prompt;

use super::{Connection, Result};

impl Connection {
    /// Can send it under no ID. Returns its `seq`, and whether it had already been recorded.
    #[cfg(any(test, feature = "testing"))]
    pub fn session_prompt(
        &self,
        id: &SessionId,
        text: &str,
        client_msg_id: Option<ClientMessageId>,
    ) -> Result<(Seq, bool)> {
        self.prompt_carried(id, client_msg_id, Prompt::new(text))
    }

    /// Each file is added first with [`Connection::attachment_add`].
    #[cfg(any(test, feature = "testing"))]
    pub fn session_prompt_with(
        &self,
        id: &SessionId,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
    ) -> Result<(Seq, bool)> {
        self.prompt_carried(id, client_msg_id, prompt)
    }

    /// Each of its files has to have been added to the session.
    pub(crate) fn send_carried(
        &self,
        id: &SessionId,
        client_msg_id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
    ) -> Result<agent::PromptSent> {
        if prompt.selection.is_some() {
            return self.call(agent::SessionSubmit {
                id: id.clone(),
                client_msg_id,
                prompt,
                delivery: QueueDelivery::Steer,
            });
        }
        match self.call(agent::SessionSend {
            id: id.clone(),
            client_msg_id: client_msg_id.clone(),
            prompt: prompt.clone(),
        }) {
            // Goes at client protocol 7: a hub from before `SessionSend` refuses it, and takes a `/compact` as a
            // prompt.
            Err(e) if e.is_unsupported() => {
                let (seq, duplicate) = self.prompt_carried(id, Some(client_msg_id), prompt)?;
                Ok(agent::PromptSent::Recorded { seq, duplicate })
            }
            sent => sent,
        }
    }

    /// Each of its files has to have been added to the session.
    pub(crate) fn prompt_carried(
        &self,
        id: &SessionId,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
    ) -> Result<(Seq, bool)> {
        let agent::PromptRecorded { seq, duplicate } =
            self.call(agent::SessionPrompt { id: id.clone(), client_msg_id, prompt })?;
        Ok((seq, duplicate))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn session_queue(&self, id: &SessionId, client_msg_id: ClientMessageId, text: &str) -> Result<Session> {
        self.queue_carried(id, client_msg_id, Prompt::new(text))
    }

    /// Each file is added first with [`Connection::attachment_add`].
    #[cfg(any(test, feature = "testing"))]
    pub fn session_queue_with(
        &self,
        id: &SessionId,
        client_msg_id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
    ) -> Result<Session> {
        self.queue_carried(id, client_msg_id, prompt)
    }

    /// Each of its files has to have been added to the session.
    pub(crate) fn queue_carried(
        &self,
        id: &SessionId,
        client_msg_id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
    ) -> Result<Session> {
        if prompt.selection.is_some() {
            return match self.call(agent::SessionSubmit {
                id: id.clone(),
                client_msg_id,
                prompt,
                delivery: QueueDelivery::Queue,
            })? {
                agent::PromptSent::Queued { session } => Ok(*session),
                agent::PromptSent::Recorded { .. } | agent::PromptSent::Unknown => {
                    Err(super::ClientError::Unexpected("the hub didn't confirm the queue entry".into()))
                }
            };
        }
        self.call(queue::SessionQueue { id: id.clone(), client_msg_id, prompt })
    }

    pub fn session_change_queued(&self, id: &SessionId, client_msg_id: ClientMessageId, text: &str) -> Result<Session> {
        self.call(queue::SessionChangeQueued { id: id.clone(), client_msg_id, text: text.to_string() })
    }

    pub fn session_unqueue(&self, id: &SessionId, client_msg_id: ClientMessageId) -> Result<Session> {
        self.call(queue::SessionUnqueue { id: id.clone(), client_msg_id })
    }

    pub fn session_send_queued(&self, id: &SessionId, client_msg_id: ClientMessageId) -> Result<Session> {
        self.call(queue::SessionSendQueued { id: id.clone(), client_msg_id })
    }
}
