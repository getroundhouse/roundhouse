use protocol::client::ApiError;
use protocol::client::agent::PromptSent;
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, QueueIntent, QueuedPrompt};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::conversation::Sending;
use super::super::queue::IfOneIsQueued;
use super::super::{LiveSession, Unready};
use super::compact::{Asked, Unable, read_as_compaction};

impl LiveSession {
    pub(crate) async fn send(
        &self,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
        unready: Unready,
    ) -> Result<PromptSent, ApiError> {
        let slot = match self.reserve() {
            Ok(slot) => slot,
            Err(e) => {
                let seq = self.recover_recorded(client_msg_id, e).await?;
                return Ok(PromptSent::Recorded { seq, duplicate: true });
            }
        };
        let _order = self.submitting.lock().await;
        let hub = self.hub()?;
        let claims = self.available_claims(&hub);
        if let Some(compaction) = read_as_compaction(&prompt, &PromptFrom::Person, claims.as_ref()) {
            match (
                self.ask_to_compact(&hub, client_msg_id.clone(), &compaction, Sending::Sent { device }).await?,
                unready,
            ) {
                (Asked::Recorded { seq, duplicate }, _) => {
                    if !duplicate {
                        self.hand_over_line(seq, Some(slot)).await;
                    }
                    return Ok(PromptSent::Recorded { seq, duplicate });
                }
                (Asked::Unable(Unable::Busy), Unready::Queued) => {
                    let queued = QueuedPrompt {
                        intent: Some(QueueIntent::PERSON),
                        client_msg_id: client_msg_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string().into()),
                        prompt: Prompt::new(prompt.text),
                        from: PromptFrom::Person,
                        compaction: Some(compaction),
                    };
                    let session = self.queue_compaction(queued, IfOneIsQueued::QueueAnother).await?;
                    return Ok(PromptSent::Queued { session: Box::new(session) });
                }
                (Asked::Unable(why), Unready::Queued) => return Err(why.error()),
                (Asked::Unable(_), Unready::AsAPrompt) => {}
            }
        }
        let (seq, duplicate) = self.record_prompt(&hub, client_msg_id, prompt, device).await?;
        if !duplicate {
            self.hand_over_line(seq, Some(slot)).await;
        }
        Ok(PromptSent::Recorded { seq, duplicate })
    }
}
