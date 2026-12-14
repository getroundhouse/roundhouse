use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{AttachmentId, ClientDevice, ClientMessageId, Session, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use tokio::sync::oneshot;

use crate::error::internal;
use crate::hub::Hub;
use crate::session::Command;
use crate::store::Store;

impl Hub {
    pub(crate) async fn session_queue(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: ClientMessageId,
        prompt: Prompt<AttachmentId>,
        device: Option<&ClientDevice>,
    ) -> Result<Session, ApiError> {
        prompt.check()?;
        self.live_session(&id).await?.queue(client_msg_id, prompt, device).await
    }

    pub(crate) async fn session_change_queued(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: ClientMessageId,
        text: String,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.change_queued(client_msg_id, text, PromptFrom::Person).await
    }

    pub(crate) async fn session_unqueue(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: ClientMessageId,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.unqueue(client_msg_id, false).await
    }

    pub(crate) async fn session_send_queued(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: ClientMessageId,
    ) -> Result<Session, ApiError> {
        self.send_queued_now(&id, client_msg_id, None).await
    }

    pub(in crate::hub) async fn send_queued_now(
        self: &Arc<Self>,
        id: &SessionId,
        client_msg_id: ClientMessageId,
        agent: Option<crate::store::operations::Operation>,
    ) -> Result<Session, ApiError> {
        let session = self.live_session(id).await?;
        let (reply, sent) = oneshot::channel();
        session.command(Command::SendQueuedNow { agent, client_msg_id, reply }).await?;
        sent.await.map_err(|_| internal("the session has stopped"))?
    }

    /// Opening the chat wakes an idle queue. An agent still working after a restart can also take a steer
    /// that the last hub queued before it went away.
    pub(crate) async fn start_queues(self: &Arc<Self>) {
        let ids = match self.blocking(Store::sessions_with_queues).await {
            Ok(ids) => ids,
            Err(e) => return tracing::error!(name: "queue.unread", error = %e, "Couldn't read the queues"),
        };
        for id in ids {
            self.send_the_hubs(&id).await;
        }
    }
}
