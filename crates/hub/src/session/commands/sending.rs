use protocol::client::ApiError;
use protocol::client::agent::PromptSent;
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, QueueIntent, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use tokio::sync::oneshot;

use super::super::conversation::Sending;
use super::super::queue::IfOneIsQueued;
use super::super::{LiveSession, Unready};
use super::compact::{Asked, Unable, read_as_compaction};
use crate::hub::Hub;

impl LiveSession {
    pub(super) async fn handle_prompt(
        &self,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<ClientDevice>,
        unready: Unready,
        reply: oneshot::Sender<Result<PromptSent, ApiError>>,
    ) {
        let taken = match self.hub() {
            Ok(hub) => self.take(&hub, client_msg_id, prompt, device.as_ref(), unready).await,
            Err(e) => Err(e),
        };
        // Recorded or queued, so it's real and the client can stop retrying. From here, failures are reported in the
        // log, where every client can see them.
        let (sent, to_deliver) = match taken {
            Ok(taken) => taken,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let _ = reply.send(Ok(sent));
        if let Some(seq) = to_deliver {
            self.hand_over_line(seq).await;
        }
    }

    /// Returns where it's recorded too, if it's to be delivered.
    async fn take(
        &self,
        hub: &std::sync::Arc<Hub>,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
        unready: Unready,
    ) -> Result<(PromptSent, Option<Seq>), ApiError> {
        let claims = self.available_claims(hub);
        if let Some(compaction) = read_as_compaction(&prompt, &PromptFrom::Person, claims.as_ref()) {
            match (
                self.ask_to_compact(hub, client_msg_id.clone(), &compaction, Sending::Sent { device }).await?,
                unready,
            ) {
                (Asked::Recorded { seq, duplicate }, _) => {
                    return Ok((PromptSent::Recorded { seq, duplicate }, (!duplicate).then_some(seq)));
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
                    return Ok((PromptSent::Queued { session: Box::new(session) }, None));
                }
                (Asked::Unable(why), Unready::Queued) => return Err(why.error()),
                (Asked::Unable(_), Unready::AsAPrompt) => {}
            }
        }
        let (seq, recorded) = self.record_prompt(hub, client_msg_id, prompt, device).await?;
        Ok((PromptSent::Recorded { seq, duplicate: recorded.is_none() }, recorded.map(|_| seq)))
    }
}
