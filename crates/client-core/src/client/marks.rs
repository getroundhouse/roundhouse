use std::time::Instant;

use protocol::client::sessions::{MarkOutcome, ReadMarksClient, SessionMarkRead, SessionMarkUnread};
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{Seq, SessionId};

use super::{ClientError, Connection, Place, Result};

impl Connection {
    pub(crate) fn line_up_mark(&self, id: &SessionId) -> Place {
        self.lasting().marks.join(id)
    }

    pub fn session_mark_read(&self, id: &SessionId, through_seq: Seq) -> Result<()> {
        self.mark::<SessionMarkRead>(|client| client.mark_read(SessionMarkRead { id: id.clone(), through_seq }))
    }

    pub fn session_mark_unread(&self, id: &SessionId) -> Result<()> {
        self.mark::<SessionMarkUnread>(|client| client.mark_unread(SessionMarkUnread { id: id.clone() }))
    }

    fn mark<R>(&self, call: impl FnOnce(ReadMarksClient) -> rrpc::Command<MarkOutcome>) -> Result<()> {
        let client = self.ready_application()?.client(Instant::now() + RPC_TIMEOUT);
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        call(ReadMarksClient::new(client))
            .enqueue()
            .and_then(rrpc::CommandReply::wait)
            .map_err(ClientError::from)
            .and_then(|answer| match answer {
                MarkOutcome::Applied => Ok(()),
                MarkOutcome::Missing(reason) => Err(ApiError::new(ErrorCode::NotFound, reason).into()),
            })
            .inspect_err(|error| {
                if let Some(attempt) = &mut attempt {
                    attempt.failed(error);
                }
            })
    }
}
