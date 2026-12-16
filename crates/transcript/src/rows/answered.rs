//! A chat question stays where the agent asked it, with the reply beside it until the line is opened.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ElementId, ParentElement as _, Styled as _, Window, div};
use look::{Space, Type, Typeset as _};
use protocol::capability::asking::QuestionAnswer;
use protocol::model::{ChatQuestion, QuestionReply};

use super::{CallLine, block, call_line};
use crate::calls::first_line;
use crate::find::Part;

const SKIPPED: &str = "Skipped";
const UNANSWERED: &str = "Not answered";

pub(crate) struct ChatAnswers<'a> {
    pub(crate) questions: &'a [ChatQuestion],
    pub(crate) reply: Option<&'a QuestionReply>,
}

impl ChatAnswers<'_> {
    fn by_chat(&self) -> bool {
        self.reply.is_some_and(|reply| reply.by.is_some())
    }

    fn answers(&self) -> &[QuestionAnswer] {
        self.reply.map_or(&[], |reply| &reply.answers)
    }

    fn title(&self, open: bool) -> String {
        let count = self.questions.len();
        let answered = self.answers().iter().filter(|a| !a.is_empty()).count();
        if let [one] = self.questions {
            return match (open, self.reply, answered) {
                (false, _, _) => first_line(&one.question.text),
                (true, None, _) => UNANSWERED,
                (true, Some(_), 0) => "Question skipped",
                (true, Some(_), _) => "Question answered",
            }
            .to_owned();
        }
        if self.reply.is_none() {
            return format!("{count} questions");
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
        let Some(reply) = self.reply else { return Some(UNANSWERED.to_owned()) };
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
        let mut list = v_flex();
        for (i, question) in self.questions.iter().enumerate() {
            let mut prompt =
                v_flex().gap(Space::XSmall).child(text(i, Part::Question, &question.question.text).emphasis());
            if let Some(context) = &question.context {
                prompt = prompt.child(text(i, Part::QuestionContext, context).text_color(colors.text_muted));
            }
            let mut item = v_flex().p(Space::Medium).gap(Space::Medium).typeset(Type::Body, window).child(prompt);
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
        let mut questions = [places()];
        questions[0].question.options[1].label = "Home (recommended)".into();
        let answer = QuestionAnswer { picked: vec![0, 1], typed: Some("Home (recommended)\nOn mobile only.".into()) };
        let reply = sent(vec![answer]);
        let row = ChatAnswers { questions: &questions, reply: Some(&reply) };

        assert_eq!(row.title(false), "Where should the badge appear?");
        assert_eq!(
            row.summary().as_deref(),
            Some("You chose “Sidebar, Home (recommended)” · You wrote “Home (recommended)”")
        );
        assert_eq!(row.title(true), "Question answered");
        assert_eq!(choices(&questions[0], &reply.answers[0]), "Sidebar, Home (recommended)");
    }

    #[test]
    fn writing_is_attributed_to_whoever_answered_even_before_a_chat_name_arrives() {
        let questions = [places()];
        let reply = sent(vec![QuestionAnswer { picked: vec![], typed: Some("Neither".into()) }]);
        let summary = |reply: &QuestionReply| ChatAnswers { questions: &questions, reply: Some(reply) }.summary();

        assert_eq!(summary(&reply).as_deref(), Some("You wrote “Neither”"));
        let reply = QuestionReply { by: Some("another".into()), ..reply };
        assert_eq!(summary(&reply).as_deref(), Some("“Neither”"));
    }

    #[test]
    fn a_missing_reply_is_distinct_from_a_skip() {
        let questions = [places()];
        let skipped = sent(vec![QuestionAnswer::default()]);
        let absent = ChatAnswers { questions: &questions, reply: None };
        let row = ChatAnswers { questions: &questions, reply: Some(&skipped) };

        assert_eq!(absent.summary().as_deref(), Some("Not answered"));
        assert_eq!(row.summary().as_deref(), Some("Skipped"));
        assert_eq!(row.title(true), "Question skipped");
    }

    #[test]
    fn a_group_counts_questions_once_even_when_one_has_multiple_choices() {
        let questions = [places(), places()];
        let mut reply = sent(vec![QuestionAnswer::default(), QuestionAnswer { picked: vec![0, 1], typed: None }]);
        let row = ChatAnswers { questions: &questions, reply: Some(&reply) };

        assert_eq!(row.title(false), "You answered 1 of 2 questions");
        assert_eq!(row.summary().as_deref(), Some("Sidebar, Home"));

        reply.answers[1] = QuestionAnswer::default();
        let row = ChatAnswers { questions: &questions, reply: Some(&reply) };
        assert_eq!(row.title(false), "You skipped 2 questions");
        assert_eq!(row.summary(), None);
    }
}
