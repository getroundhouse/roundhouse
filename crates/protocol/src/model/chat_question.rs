//! A question addressed to a chat can outlive the turn that asked it. Only ordinary answers may be recorded.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{ApprovalId, Place, QueuedPrompt, Rev, Seq, SessionId};
use crate::capability::asking::{Choose, Question, QuestionAnswer, TypedAnswer};
use crate::prompt::PromptFrom;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatQuestion {
    #[serde(flatten)]
    #[n(1)]
    pub question: Question,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub context: Option<String>,
}

/// An answer in the queue hides its question. A dropped answer reopens it with the answer as a draft.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestion {
    #[n(1)]
    pub session_id: SessionId,
    #[n(2)]
    pub question_id: ApprovalId,
    #[n(3)]
    pub seq: Seq,
    #[n(4)]
    pub place: Place,
    #[n(5)]
    pub questions: Vec<ChatQuestion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(6)]
    pub draft: Vec<QuestionAnswer>,
    #[n(7)]
    pub rev: Rev,
}

impl OpenQuestion {
    pub fn queued_reply<'a>(&self, queue: &'a [QueuedPrompt]) -> Option<&'a QuestionReply> {
        queue.iter().find_map(|item| {
            if let PromptFrom::QuestionReply { question_id, reply, .. } = &item.from
                && *question_id == self.question_id
            {
                return Some(reply.as_ref());
            }
            None
        })
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub by: Option<SessionId>,
    #[n(2)]
    pub answers: Vec<QuestionAnswer>,
}

/// The original question points at the prompt so its delivery status follows the same rules as any prompt.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentQuestionReply {
    #[n(1)]
    pub prompt: Seq,
    #[serde(flatten)]
    #[n(2)]
    pub reply: QuestionReply,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum QuestionProblem {
    #[error("ask at least one question")]
    Empty,
    #[error("give the text of each question")]
    NoText,
    #[error("only ordinary questions can be answered in chat")]
    Unsupported,
    #[error("offer options or allow a written answer")]
    NoAnswer,
    #[error("each option needs a distinct, nonempty label")]
    Label,
    #[error("recommend at most one option unless the question allows several choices")]
    Recommendations,
    #[error("give one answer or an explicit skip for each question")]
    Incomplete,
    #[error("the answer contains a choice or writing the question doesn’t allow")]
    Invalid,
}

impl ChatQuestion {
    pub fn check_group(questions: &[Self]) -> Result<(), QuestionProblem> {
        if questions.is_empty() {
            return Err(QuestionProblem::Empty);
        }
        for item in questions {
            let q = &item.question;
            if q.text.trim().is_empty() {
                return Err(QuestionProblem::NoText);
            }
            if !matches!(q.typed, TypedAnswer::Yes | TypedAnswer::No)
                || !matches!(q.choose, Choose::One | Choose::Several)
                || q.header.is_some()
                || q.options.iter().any(|option| option.preview.is_some())
            {
                return Err(QuestionProblem::Unsupported);
            }
            if q.options.is_empty() && q.typed == TypedAnswer::No {
                return Err(QuestionProblem::NoAnswer);
            }
            if !q.several() && q.options.iter().filter(|option| option.recommended).count() > 1 {
                return Err(QuestionProblem::Recommendations);
            }
            let mut labels = HashSet::new();
            for option in &q.options {
                let label = option.label.trim();
                if label.is_empty() || !labels.insert(label) {
                    return Err(QuestionProblem::Label);
                }
            }
        }
        Ok(())
    }

    /// The client sends positions. An agent sends labels. Both end up in the order shown on the card.
    pub fn by_label(&self, picked: &[String], typed: Option<String>) -> Result<QuestionAnswer, QuestionProblem> {
        let mut positions = Vec::with_capacity(picked.len());
        for label in picked {
            let index = self.question.options.iter().position(|option| option.label == *label);
            let place = index.and_then(|i| u32::try_from(i).ok()).ok_or(QuestionProblem::Invalid)?;
            positions.push(place);
        }
        positions.sort_unstable();
        let answer = QuestionAnswer { picked: positions, typed };
        if answer.is_empty() {
            return Err(QuestionProblem::Incomplete);
        }
        Self::check_answers(std::slice::from_ref(self), std::slice::from_ref(&answer))?;
        Ok(answer)
    }

    /// A draft can end before the last question and can include a field with only spaces.
    pub fn check_draft(questions: &[Self], draft: &[QuestionAnswer]) -> Result<(), QuestionProblem> {
        Self::check_group(questions)?;
        if draft.len() > questions.len() {
            return Err(QuestionProblem::Incomplete);
        }
        for (item, answer) in questions.iter().zip(draft) {
            if !item.question.takes(answer) {
                return Err(QuestionProblem::Invalid);
            }
        }
        Ok(())
    }

    /// Empty entries stand for skips. Missing entries would shift the answers to later questions.
    pub fn check_answers(questions: &[Self], answers: &[QuestionAnswer]) -> Result<(), QuestionProblem> {
        Self::check_draft(questions, answers)?;
        if questions.len() != answers.len() {
            return Err(QuestionProblem::Incomplete);
        }
        for answer in answers {
            if !answer.picked.is_sorted() || answer.typed.as_ref().is_some_and(|text| text.trim().is_empty()) {
                return Err(QuestionProblem::Invalid);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn item(value: Value) -> ChatQuestion {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_questions_with_an_ordinary_answer_can_be_kept() {
        assert_eq!(ChatQuestion::check_group(&[]), Err(QuestionProblem::Empty));
        for bad in [
            json!({"text":" "}),
            json!({"text":"Why?", "typed":"no"}),
            json!({"text":"Why?", "typed":"secret"}),
            json!({"text":"Why?", "choose":"all"}),
            json!({"text":"Where?", "options":[{"label":" " }]}),
            json!({"text":"Where?", "options":[{"label":"Here"}, {"label":" Here "}]}),
            json!({"text":"Where?", "options":[{"label":"Here","preview":"large"}]}),
        ] {
            assert!(ChatQuestion::check_group(&[item(bad.clone())]).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_question_with_checkboxes_can_recommend_several_options() {
        let mut q = item(json!({
            "text":"Which builds?",
            "options":[{"label":"Linux","recommended":true},{"label":"Mac","recommended":true}]
        }));
        assert_eq!(ChatQuestion::check_group(std::slice::from_ref(&q)), Err(QuestionProblem::Recommendations));
        q.question.choose = Choose::Several;
        ChatQuestion::check_group(std::slice::from_ref(&q)).unwrap();
        assert_eq!(q.by_label(&["Mac".into()], None).unwrap().picked, [1]);
    }

    #[test]
    fn picking_by_label_and_by_position_respects_the_same_limits() {
        let mut q = item(json!({
            "text":"Which builds?", "context":"Both are failing.",
            "options":[{"label":"Linux"},{"label":"Mac"}]
        }));
        let both = ["Mac".to_owned(), "Linux".to_owned()];
        assert!(q.by_label(&both, None).is_err());
        assert!(q.by_label(&[], None).is_err());
        assert!(q.by_label(&[], Some(" ".into())).is_err());
        q.question.choose = Choose::Several;
        assert!(q.by_label(&["Mac".into(), "Mac".into()], None).is_err());
        assert!(q.by_label(&["Other".into()], None).is_err());
        let answer = q.by_label(&both, Some("Start with Linux.".into())).unwrap();
        assert_eq!(answer.picked, [0, 1]);
        assert_eq!(answer.typed.as_deref(), Some("Start with Linux."));
        let group = std::slice::from_ref(&q);
        ChatQuestion::check_answers(group, std::slice::from_ref(&answer)).unwrap();
        let reversed = QuestionAnswer { picked: vec![1, 0], typed: None };
        assert_eq!(ChatQuestion::check_answers(group, &[reversed]), Err(QuestionProblem::Invalid));
        q.question.typed = TypedAnswer::No;
        assert!(ChatQuestion::check_answers(&[q], &[answer]).is_err());
    }

    #[test]
    fn drafts_can_be_unfinished_but_must_fit_the_questions() {
        let questions =
            [item(json!({"text":"Why?"})), item(json!({"text":"Where?", "options":[{"label":"Here"}], "typed":"no"}))];
        let blank = QuestionAnswer { typed: Some("  \n".into()), ..Default::default() };
        let mut draft = vec![blank.clone()];
        ChatQuestion::check_draft(&questions, &draft).unwrap();
        assert_eq!(ChatQuestion::check_answers(&questions, &draft), Err(QuestionProblem::Incomplete));
        draft.push(QuestionAnswer::default());
        ChatQuestion::check_draft(&questions, &draft).unwrap();
        assert_eq!(ChatQuestion::check_answers(&questions, &draft), Err(QuestionProblem::Invalid));
        draft[1] = blank;
        assert_eq!(ChatQuestion::check_draft(&questions, &draft), Err(QuestionProblem::Invalid));
        draft[1] = QuestionAnswer { picked: vec![1], typed: None };
        assert_eq!(ChatQuestion::check_draft(&questions, &draft), Err(QuestionProblem::Invalid));
        assert_eq!(ChatQuestion::check_draft(&questions[..1], &draft), Err(QuestionProblem::Incomplete));
        let secret = item(json!({"text":"Token?", "typed":"secret"}));
        assert_eq!(ChatQuestion::check_draft(&[secret], &draft[..1]), Err(QuestionProblem::Unsupported));
    }

    #[test]
    fn skipping_the_first_question_keeps_the_second_answer_in_place() {
        let questions = [item(json!({"text":"Which builds?"})), item(json!({"text":"Why?"}))];
        let why = questions[1].by_label(&[], Some("The test timed out.".into())).unwrap();
        assert_eq!(
            ChatQuestion::check_answers(&questions, std::slice::from_ref(&why)),
            Err(QuestionProblem::Incomplete)
        );
        ChatQuestion::check_answers(&questions, &[QuestionAnswer::default(), why]).unwrap();
        ChatQuestion::check_answers(&questions, &[QuestionAnswer::default(), QuestionAnswer::default()]).unwrap();
    }
}
