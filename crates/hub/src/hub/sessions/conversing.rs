//! Conversation mode, as clients ask for it.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{ClientDevice, Ending, MessageId, Session, SessionId, SpokenThrough};
use tokio::sync::watch;

use super::super::Hub;
use crate::store::Store;

impl Hub {
    /// Turns conversation mode on, or moves the conversation to `device` if it's on.
    pub(crate) async fn session_conversation_start(
        self: &Arc<Self>,
        id: SessionId,
        device: ClientDevice,
    ) -> Result<Session, ApiError> {
        let chat = self.scheduled_session(&id).await?;
        chat.change(move |store, chat| store.start_conversation(chat, &device)).await?;
        self.session_get(id).await
    }

    pub(crate) async fn session_conversation_end(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        self.scheduled_session(&id).await?.change(Store::end_conversation).await?;
        self.session_get(id).await
    }

    pub(crate) async fn session_reply_heard(
        self: &Arc<Self>,
        id: SessionId,
        device: Option<ClientDevice>,
        message: MessageId,
        ending: Ending,
    ) -> Result<(), ApiError> {
        let chat = self.scheduled_session(&id).await?;
        chat.change(move |store, chat| store.reply_ended(chat, device.as_ref(), &message, ending)).await?;
        Ok(())
    }

    /// `closed` says when the connection the device reads the reply on has closed.
    pub(crate) async fn session_speaking(
        self: &Arc<Self>,
        id: SessionId,
        device: Option<ClientDevice>,
        closed: watch::Receiver<bool>,
        through: SpokenThrough,
    ) -> Result<(), ApiError> {
        let chat = self.scheduled_session(&id).await?;
        chat.change(move |store, chat| store.read_out(chat, device.as_ref(), through, closed)).await?;
        Ok(())
    }
}
