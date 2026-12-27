use std::sync::Arc;

use protocol::attachment::Attachment;
use protocol::client::ApiError;
use protocol::event::EventBody;
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::conversation::Sending;
use super::super::{LiveSession, Origin};
use crate::hub::Hub;

impl LiveSession {
    /// Records the person's prompt, with the hub's record of each file it carries, as [`LiveSession::record_carrying`]
    /// does. The person sent it from `device`.
    pub(super) async fn record_prompt(
        &self,
        hub: &Arc<Hub>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
    ) -> Result<(Seq, bool), ApiError> {
        let id = self.id.clone();
        let asked = prompt.files.clone();
        let prompt = prompt.with_files(hub.blocking(move |store| store.attachments(&id, &asked)).await?);
        let sent = Sending::Sent { device };
        self.record_carrying(hub, client_msg_id, prompt, PromptFrom::Person, sent).await
    }

    /// The flag says whether it had been recorded already. Only a written one names an untitled chat. `sending`
    /// decides what it does to conversation mode, and whether it goes as said out loud.
    pub(in super::super) async fn record_carrying(
        &self,
        hub: &Arc<Hub>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<Attachment>,
        from: PromptFrom,
        sending: Sending<'_>,
    ) -> Result<(Seq, bool), ApiError> {
        // A retry cannot switch the agent back or disturb the turn that took the first submission.
        if let Some(seq) = self.sent_before(hub, client_msg_id.clone()).await? {
            return Ok((seq, true));
        }
        if self.state.lock().progress.queue.full() {
            return Err(super::busy());
        }
        self.can_be_asked(hub).await?;
        let written = from.is_written();
        let sent_as = client_msg_id.clone();
        let (event, duplicate, prompt) = {
            let _guard = hub.prompt_guard().await?;
            let mut prepared = self.prepare_prompt(hub, &prompt, sending).await?;
            let _in_order = self.recording.lock().await;
            let mut admitted = prepared.admit(self, hub).await?;
            // Decided in order with what's recorded, which is all that turns the mode on or off.
            let (prompt, interaction) = sending.admit(&self.state.lock(), prompt)?;
            admitted.interaction = interaction;
            let switched = admitted.fresh.is_some();
            let relaunch = admitted.settings.as_ref().is_some_and(|settings| settings.model.is_some());
            let body = EventBody::UserPrompt { client_msg_id, prompt: prompt.clone(), from };
            let (event, duplicate) = self.record_in_order(Origin::Hub, body, None, |_| Ok(admitted)).await?;
            if !duplicate && switched {
                self.forget_conversation(hub).await;
            } else if !duplicate && relaunch {
                self.cache_forgotten().await;
            }
            if !duplicate && written {
                self.state.lock().prompted_from.sent(event.seq, sent_as.as_ref(), sending);
            }
            (event, duplicate, prompt)
        };
        if written && !duplicate {
            hub.title_from_prompt(&self.id, &self.workspace_id, &prompt).await;
        }
        Ok((event.seq, duplicate))
    }

    /// A retry of a recorded prompt gets its original reply even if the hub would refuse it now.
    pub(super) async fn sent_before(
        &self,
        hub: &Hub,
        client_msg_id: Option<ClientMessageId>,
    ) -> Result<Option<Seq>, ApiError> {
        let Some(client_msg_id) = client_msg_id else { return Ok(None) };
        let id = self.id.clone();
        hub.blocking(move |store| store.sent_at(&id, &client_msg_id)).await
    }
}
