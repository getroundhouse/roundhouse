use protocol::client::{ApiError, HubNotice};
use protocol::event::EventBody;
use protocol::model::RunId;
use tracing::warn;

use super::{LiveSession, Origin};
use crate::hub::Hub;

impl LiveSession {
    pub(crate) async fn ask_question(
        &self,
        run: RunId,
        question_id: protocol::model::ApprovalId,
        questions: Vec<protocol::model::ChatQuestion>,
    ) -> Result<(), ApiError> {
        let event = EventBody::QuestionAsked { question_id, questions, reply: None };
        self.record_unless(Origin::Hub, event, None, |state| {
            let current =
                state.capabilities.as_ref().is_some_and(|c| c.run == run && c.claims.asking.chat_questions.is_some());
            (state.agent.map(|a| a.run) != Some(run) || !current)
                .then(|| ApiError::new(protocol::client::ErrorCode::Conflict, protocol::worker::ASK_PARENT))
        })
        .await?;
        Ok(())
    }

    pub(super) async fn announce_questions(&self, hub: &Hub) {
        let id = self.id.clone();
        match hub.blocking(move |store| store.open_questions(&id)).await {
            Ok(questions) => {
                for question in questions {
                    hub.notify(HubNotice::OpenQuestion(question));
                }
            }
            Err(e) => {
                warn!(name: "session.questions_not_read", session_id = %self.id, error = %e, "Couldn't read the chat's questions");
            }
        }
    }
}
