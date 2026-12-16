//! The person and a different chat send the same answer. The connection determines who answered.

use std::sync::Arc;

use protocol::client::drafts::{ChatQuestionAnswers, ChatQuestionDraft};
use protocol::client::{ApiError, HubNotice};
use protocol::link::Link;
use protocol::model::{OpenQuestion, QuestionReply, SessionId};
use serde_json::{Value, json};

use super::{Hub, new_id};

impl Hub {
    pub(crate) async fn draft_question(&self, draft: ChatQuestionDraft) -> Result<OpenQuestion, ApiError> {
        let ChatQuestionAnswers { id, question_id, answers } = draft.change;
        let open =
            self.committing(move |store| store.draft_question(&id, &question_id, &answers, draft.typed_at_ms)).await?;
        self.notify(HubNotice::OpenQuestion(open.clone()));
        Ok(open)
    }

    pub(crate) async fn answer_question(
        self: &Arc<Self>,
        change: ChatQuestionAnswers,
        by: Option<SessionId>,
    ) -> Result<(), ApiError> {
        let ChatQuestionAnswers { id, question_id, answers } = change;
        let session = self.live_session(&id).await?;
        let reply = QuestionReply { by, answers };
        let (open, _) = session
            .queue_with(move |store| store.reply_to_question(&id, &question_id, reply, new_id().into(), told))
            .await?;
        self.notify(HubNotice::OpenQuestion(open));
        session.send_the_hubs_soon();
        Ok(())
    }
}

/// Include the questions so the answer makes sense after compaction.
pub(super) fn told(open: &OpenQuestion, reply: &QuestionReply) -> String {
    let by = reply.by.clone().map_or_else(|| "person".to_owned(), |id| Link::Session(id).to_string());
    let answers: Vec<Value> = open
        .questions
        .iter()
        .zip(&reply.answers)
        .map(|(q, a)| {
            let mut item = json!({"question":q.question.text});
            if a.is_empty() {
                item["skip"] = json!(true);
            }
            if !a.picked.is_empty() {
                item["picked"] =
                    json!(a.picked.iter().map(|&i| &q.question.options[i as usize].label).collect::<Vec<_>>());
            }
            if let Some(text) = &a.typed {
                item["typed"] = json!(text);
            }
            item
        })
        .collect();
    json!({"from":"roundhouse","happened":"question_answered","question_id":open.question_id,
        "answered_by":by,"answers":answers})
    .to_string()
}
