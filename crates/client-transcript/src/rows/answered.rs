//! A chat question stays where the agent asked it. Open the line to see the answers or why it was withdrawn.

use ::transcript::calls::first_line;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ElementId, ParentElement as _, Styled as _, Window, div};
use look::{Space, Type, Typeset as _};
use protocol::capability::asking::QuestionAnswer;
use protocol::model::{ChatQuestion, QuestionReply};

use super::{CallLine, block, call_line};
use crate::find::Part;

const SKIPPED: &str = "Skipped";
const UNANSWERED: &str = "Not answered";

pub(crate) struct ChatAnswers {
    pub(crate) questions: Vec<ChatQuestion>,
    pub(crate) outcome: Outcome,
}

pub(crate) enum Outcome {
    Reply(QuestionReply),
    Withdrawn(String),
    Unanswered,
}

impl ChatAnswers {
    fn by_chat(&self) -> bool {
        matches!(&self.outcome, Outcome::Reply(reply) if reply.by.is_some())
    }

    fn answers(&self) -> &[QuestionAnswer] {
        match &self.outcome {
            Outcome::Reply(reply) => &reply.answers,
            Outcome::Withdrawn(_) | Outcome::Unanswered => &[],
        }
    }

    fn title(&self, open: bool) -> String {
        let count = self.questions.len();
        let answered = self.answers().iter().filter(|a| !a.is_empty()).count();
        if let [one] = self.questions.as_slice() {
            return match (open, &self.outcome, answered) {
                (false, _, _) => first_line(&one.question.text),
                (true, Outcome::Unanswered, _) => UNANSWERED,
                (true, Outcome::Withdrawn(_), _) => "Question withdrawn",
                (true, Outcome::Reply(_), 0) => "Question skipped",
                (true, Outcome::Reply(_), _) => "Question answered",
            }
            .to_owned();
        }
        match &self.outcome {
            Outcome::Unanswered => return format!("{count} questions"),
            Outcome::Withdrawn(_) => {
                if !open && let Some(first) = self.questions.first() {
                    return first_line(&first.question.text).to_owned();
                }
                return format!("{count} questions withdrawn");
            }
            Outcome::Reply(_) => {}
        }
        let total = if answered == count { count.to_string() } else { format!("{answered} of {count}") };
        match (self.by_chat(), answered) {
            (false, 0) => format!("You skipped {count} questions"),
            (false, _) => format!("You answered {total} questions"),
            (true, 0) => format!("{count} questions skipped"),
            (true, _) => format!("{total} questions"),
        }
    }

    fn summary(&self) -> Option<String> {
        let reply = match &self.outcome {
            Outcome::Unanswered => return Some(UNANSWERED.to_owned()),
            Outcome::Withdrawn(_) => {
                return Some(match self.questions.len().saturating_sub(1) {
                    0 => "Withdrawn".to_owned(),
                    others => format!("+{others} more · Withdrawn"),
                });
            }
            Outcome::Reply(reply) => reply,
        };
        let single = self.questions.len() == 1;
        let mut parts = Vec::new();
        for (question, answer) in self.questions.iter().zip(&reply.answers) {
            let mut add = |label: &str, words: &str| {
                let words = first_line(words);
                parts.push(match (single, self.by_chat()) {
                    (false, _) => words.to_string(),
                    (true, true) => format!("“{words}”"),
                    (true, false) => format!("{label} “{words}”"),
                });
            };
            if !answer.picked.is_empty() {
                add("You chose", &choices(question, answer));
            }
            if let Some(written) = &answer.typed {
                add("You wrote", written);
            }
        }
        if parts.is_empty() { single.then(|| SKIPPED.to_owned()) } else { Some(parts.join(" · ")) }
    }

    pub(crate) fn line(&self, id: impl Into<ElementId>, open: bool, by: Option<look::Chip>) -> CallLine {
        let title = self.title(open);
        let mut label = title.clone();
        let mut line = call_line(id, IconName::MessageCircleQuestionMark, title).open(open);
        if !open && let Some(summary) = self.summary() {
            label.push(' ');
            label.push_str(&summary);
            line = line.summary(summary);
        }
        if let Some(chat) = by {
            label.push_str(", answered by ");
            label.push_str(&chat.name());
            line = line.set_apart("answered by").chip(chat);
        } else if self.by_chat() {
            label.push_str(", answered by another chat");
            line = line.set_apart("answered by another chat");
        }
        line.accessibility_label(label)
    }

    pub(crate) fn details(&self, mut text: impl FnMut(usize, Part, &str) -> Div, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let muted = || div().text_color(colors.text_muted);
        let labeled = |label: &'static str, value: Div| {
            h_flex()
                .items_start()
                .gap(Space::Small)
                .child(muted().flex_none().child(label))
                .child(value.min_w_0().flex_1())
        };
        let item = || v_flex().p(Space::Medium).gap(Space::Medium).typeset(Type::Body, window);
        if let Outcome::Withdrawn(why) = &self.outcome {
            let prompts = self.questions.iter().enumerate().map(|(i, q)| prompt(i, q, &mut text, cx));
            return item()
                .child(v_flex().gap(Space::Small).children(prompts))
                .child(labeled("Reason", text(self.questions.len(), Part::WithdrawalReason, why)));
        }
        let mut list = v_flex();
        for (i, question) in self.questions.iter().enumerate() {
            let mut item = item().child(prompt(i, question, &mut text, cx));
            match self.answers().get(i) {
                None => item = item.child(muted().child(UNANSWERED)),
                Some(answer) if answer.is_empty() => item = item.child(muted().child(SKIPPED)),
                Some(answer) => {
                    if !answer.picked.is_empty() {
                        let label = if self.by_chat() { "Chose" } else { "You chose" };
                        item = item.child(labeled(label, text(i, Part::Answered, &choices(question, answer))));
                    }
                    if let Some(written) = &answer.typed {
                        let label = if self.by_chat() { "Wrote" } else { "You wrote" };
                        item = item.child(labeled(label, text(i, Part::AnswerNote, written)));
                    }
                }
            }
            list = list.when(i > 0, |d| d.child(block::separator())).child(item);
        }
        list
    }
}

fn prompt(i: usize, question: &ChatQuestion, text: &mut impl FnMut(usize, Part, &str) -> Div, cx: &App) -> Div {
    let prompt = v_flex().gap(Space::XSmall).child(text(i, Part::Question, &question.question.text).emphasis());
    prompt.when_some(question.context.as_ref(), |d, context| {
        d.child(text(i, Part::QuestionContext, context).text_color(look::colors(cx).text_muted))
    })
}

fn choices(question: &ChatQuestion, answer: &QuestionAnswer) -> String {
    let labels =
        answer.picked.iter().filter_map(|&at| question.question.options.get(at as usize).map(|o| o.label.as_str()));
    labels.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::question;

    use super::*;

    fn places() -> ChatQuestion {
        let mut question = question("Where should the badge appear?", &["Sidebar", "Home"], true);
        question.options[0].recommended = true;
        ChatQuestion { question, context: Some("Both show your workspaces.".into()) }
    }

    fn sent(answers: Vec<QuestionAnswer>) -> QuestionReply {
        QuestionReply { by: None, answers }
    }

    #[test]
    fn the_question_leads_and_the_preview_keeps_the_exact_labels() {
        let mut questions = vec![places()];
        questions[0].question.options[1].label = "Home (recommended)".into();
        let answer = QuestionAnswer { picked: vec![0, 1], typed: Some("Home (recommended)\nOn mobile only.".into()) };
        let reply = sent(vec![answer]);
        let row = ChatAnswers { questions, outcome: Outcome::Reply(reply) };

        assert_eq!(row.title(false), "Where should the badge appear?");
        assert_eq!(
            row.summary().as_deref(),
            Some("You chose “Sidebar, Home (recommended)” · You wrote “Home (recommended)”")
        );
        assert_eq!(row.title(true), "Question answered");
        assert_eq!(choices(&row.questions[0], &row.answers()[0]), "Sidebar, Home (recommended)");
    }

    #[test]
    fn writing_is_attributed_to_whoever_answered_even_before_a_chat_name_arrives() {
        let summary = |by| {
            let answer = QuestionAnswer { picked: vec![], typed: Some("Neither".into()) };
            let reply = QuestionReply { by, answers: vec![answer] };
            ChatAnswers { questions: vec![places()], outcome: Outcome::Reply(reply) }.summary()
        };

        assert_eq!(summary(None).as_deref(), Some("You wrote “Neither”"));
        assert_eq!(summary(Some("another".into())).as_deref(), Some("“Neither”"));
    }

    #[test]
    fn a_missing_reply_is_distinct_from_a_skip() {
        let skipped = sent(vec![QuestionAnswer::default()]);
        let absent = ChatAnswers { questions: vec![places()], outcome: Outcome::Unanswered };
        let row = ChatAnswers { questions: vec![places()], outcome: Outcome::Reply(skipped) };

        assert_eq!(absent.summary().as_deref(), Some("Not answered"));
        assert_eq!(row.summary().as_deref(), Some("Skipped"));
        assert_eq!(row.title(true), "Question skipped");
    }

    #[test]
    fn a_group_counts_questions_once_even_when_one_has_multiple_choices() {
        let group = |second| ChatAnswers {
            questions: vec![places(), places()],
            outcome: Outcome::Reply(sent(vec![QuestionAnswer::default(), second])),
        };
        let row = group(QuestionAnswer { picked: vec![0, 1], typed: None });

        assert_eq!(row.title(false), "You answered 1 of 2 questions");
        assert_eq!(row.summary().as_deref(), Some("Sidebar, Home"));

        let row = group(QuestionAnswer::default());
        assert_eq!(row.title(false), "You skipped 2 questions");
        assert_eq!(row.summary(), None);
    }
}
