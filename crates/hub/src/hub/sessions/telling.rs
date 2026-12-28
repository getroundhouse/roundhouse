use protocol::client::{ApiError, HubNotice};
use protocol::model::{Session, SessionId, SubagentId};

use super::super::Hub;

impl Hub {
    /// Read back from the store rather than put together by the caller, so what's sent and its revision always belong
    /// together.
    pub(crate) async fn announce_session(&self, id: SessionId) -> Result<Session, ApiError> {
        let session = self.blocking(move |store| store.get_session(&id)).await?.session;
        self.notify(HubNotice::Session(session.clone()));
        Ok(session)
    }

    /// Closing a chat clears what was typed in answer to its questions.
    pub(super) async fn announce_questions(&self, id: SessionId) -> Result<(), ApiError> {
        for question in self.blocking(move |store| store.open_questions(&id)).await? {
            self.notify(HubNotice::OpenQuestion(question));
        }
        Ok(())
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
}
