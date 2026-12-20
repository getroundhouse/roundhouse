use protocol::client::{ApiError, HubNotice};
use protocol::model::{Ending, MessageId, Session, SessionId, SettledBy, SubagentId};

use super::super::Hub;

impl Hub {
    /// Read back from the store rather than put together by the caller, so what's sent and its revision always belong
    /// together.
    pub(crate) async fn announce_session(&self, id: SessionId) -> Result<Session, ApiError> {
        let session = self.blocking(move |store| store.get_session(&id)).await?.session;
        self.notify(HubNotice::Session(session.clone()));
        Ok(session)
    }

    /// Read back from the store as the session is.
    pub(crate) async fn announce_subagents(&self, id: SessionId, changed: Vec<SubagentId>) -> Result<(), ApiError> {
        let subagents = self
            .blocking(move |store| {
                let records = changed.iter().map(|subagent| store.get_subagent(&id, subagent));
                records.filter_map(Result::transpose).collect::<Result<Vec<_>, _>>()
            })
            .await?;
        for subagent in subagents {
            self.notify(HubNotice::Subagent(subagent));
        }
        Ok(())
    }

    /// Records how the reply `message` was heard, and tells everyone following the feed, unless how it ended is kept
    /// already.
    pub(crate) async fn reply_heard_kept(
        &self,
        id: SessionId,
        message: MessageId,
        ending: Ending,
        by: SettledBy,
    ) -> Result<(), ApiError> {
        if let Some(heard) = self.blocking(move |store| store.keep_reply_heard(&id, &message, ending, by)).await? {
            self.notify(HubNotice::ReplyHeard(heard));
        }
        Ok(())
    }
}
