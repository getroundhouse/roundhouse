use std::time::Instant;

use protocol::client::ApiError;
use protocol::client::chats::{ChatRefusal, ChatsClient, MarkRead, MarkUnread};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{ChatId, Seq};

use super::{ClientError, Connection, Place, Result};

impl Connection {
    pub(crate) fn line_up_mark(&self, id: &ChatId) -> Place {
        self.lasting().marks.join(id)
    }

    pub fn chat_mark_read(&self, id: &ChatId, through_seq: Seq) -> Result<()> {
        self.mark::<MarkRead>(|client| client.mark_read(MarkRead { id: id.clone(), through_seq }))
    }

    pub fn chat_mark_unread(&self, id: &ChatId) -> Result<()> {
        self.mark::<MarkUnread>(|client| client.mark_unread(MarkUnread { id: id.clone() }))
    }

    fn mark<R>(
        &self,
        call: impl FnOnce(ChatsClient) -> rrpc::Command<std::result::Result<(), ChatRefusal>>,
    ) -> Result<()> {
        let client = self.ready_application()?.client_until(Instant::now() + RPC_TIMEOUT);
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        call(client)
            .enqueue()
            .and_then(rrpc::CommandReply::wait)
            .map_err(ClientError::from)
            .and_then(|answer| answer.map_err(|e| ApiError::from(e).into()))
            .inspect_err(|error| {
                if let Some(attempt) = &mut attempt {
                    attempt.failed(error);
                }
            })
    }
}
