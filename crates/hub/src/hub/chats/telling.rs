use protocol::client::{ApiError, HubNotice};
use protocol::model::{ChatId, SubagentId};

use super::super::Hub;

impl Hub {
    /// Closing a chat clears what was typed in answer to its questions.
    pub(super) async fn announce_questions(&self, id: ChatId) -> Result<(), ApiError> {
        for question in self.blocking(move |store| store.open_questions(&id)).await? {
            self.notify(HubNotice::OpenQuestion(question));
        }
        Ok(())
    }

    /// Read back from the store as the chat is.
    pub(crate) async fn announce_subagents(&self, id: ChatId, changed: Vec<SubagentId>) -> Result<(), ApiError> {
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
