//! Once settled, both chat questions and native requests open from a single line in the transcript.

use ::transcript::calls::first_line;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, SharedString, Styled,
    TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Typeset as _};
use protocol::capability::asking::Question;
use protocol::model::Seq;

use super::around::{AnswerTo, Around, Asked, Settled};
use super::line::{self, CallLine, call_line};
use super::text::place;
use super::tools::{Toggle, block};
use super::{InRow, Shared, empty, row};
use crate::find::{self, FindLook, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::selection::Pieces;
use crate::texts::Plain;

const ICON: IconName = IconName::MessageCircleQuestionMark;
const NOT_ANSWERED: &str = "Not answered";
const BETWEEN: &str = " · ";
/// Puts the arrow beside the first line of an answer at body size.
const ARROW_DROP: f32 = 3.0;

pub(super) fn draw(seq: Seq, around: &Around, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    if let Some(card) = &around.card {
        return row()
            .child(card.clone())
            .when_some(
                around.prompt.note("The agent didn’t receive this answer. You can send it again."),
                |d, note| {
                    d.child(line::prompt_note(ItemKey::Event(seq, 0).element("answer-dropped"), note, window, cx))
                },
            )
            .into_any_element();
    }
    let Some(asked) = &around.asked else { return empty() };
    let find = FindLook::default();
    let key = &ItemKey::Event(seq, 0);
    let open = around.open;
    let toggle = Toggle {
        seq,
        excerpt: false,
        background: None,
        key,
        fold: Fold::Output,
        open,
        shared,
        find: &find,
        in_row: InRow::Own(0),
    };
    let line = match asked {
        Asked::Native { questions, settled } => {
            let line = native_line(questions, settled, &toggle);
            let opened = || (!questions.is_empty()).then(|| answers(questions, settled, &toggle, window, cx));
            line::drawn(line, None, opened, &toggle, window, cx)
        }
        Asked::Chat { answers, by } => {
            let chip = by.as_ref().map(|by| shared.chip(by, key.element("answered-by")));
            let line = answers.line(toggle.line_id(), open, chip);
            let opened = || {
                let id = key.element("asked");
                let area = block::scroll_id(&id);
                let selectable = |i, part: Text, words: &str| {
                    let toggle = Toggle { in_row: InRow::Own(i), ..toggle };
                    let id = key.element(&format!("{}-{i}", part.name()));
                    text(&toggle, part, id, words, &area, window)
                };
                let list = answers.details(selectable, window, cx).id(id.clone()).test_support();
                let scrolling = block::scrolling(&shared.selection, &id, list);
                Some(block::frame(cx).child(scrolling).into_any_element())
            };
            line::drawn(line, None, opened, &toggle, window, cx)
        }
    };
    let line = div().when(around.prompt.faint(), |line| line.opacity(0.6)).child(line);
    let note = around.prompt.note("This answer never reached the agent.");
    let note = note.map(|note| line::prompt_note(key.element("answer-note"), note, window, cx));
    row().pb(look::Space::Small).child(line).children(note).into_any_element()
}

fn native_line(questions: &[Question], settled: &Settled, toggle: &Toggle) -> CallLine {
    let title = if questions.len() > 1 { format!("Asked {} questions", questions.len()) } else { "Asked".to_string() };
    let mut line = call_line(toggle.line_id(), ICON, title);
    for header in questions.iter().filter_map(|question| question.header.clone()) {
        line = line.badge(look::badge(look::BadgeKind::Plain, header));
    }
    line.when(!toggle.open, |line| line.when_some(summary(questions, settled), CallLine::summary))
}

/// `None` where that isn't known. A typed answer of several lines shows its first, since that's all a call's line has
/// room for.
fn summary(questions: &[Question], settled: &Settled) -> Option<String> {
    if *settled == Settled::Unknown {
        return None;
    }
    let said = |(at, question): (usize, &Question)| match settled.answer_to(at, question) {
        AnswerTo::Said(answer) => Some(first_line(&answer).to_string()),
        AnswerTo::NotAnswered | AnswerTo::Unknown => None,
    };
    let answered: Vec<String> = questions.iter().enumerate().filter_map(said).collect();
    Some(if answered.is_empty() { NOT_ANSWERED.to_string() } else { answered.join(BETWEEN) })
}

fn answers(questions: &[Question], settled: &Settled, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let (key, colors) = (toggle.key, look::colors(cx));
    let id = key.element("asked");
    let area = block::scroll_id(&id);
    let mut list = v_flex().id(id.clone());
    for (i, question) in questions.iter().enumerate() {
        if i > 0 {
            list = list.child(block::separator());
        }
        let answer = settled.answer_to(i, question);
        let toggle = &Toggle { in_row: InRow::Own(i), ..*toggle };
        list = list.child(
            v_flex()
                .px(look::Space::Medium)
                .pt(look::Space::Small)
                .pb(look::Space::Medium)
                .gap(look::Space::Small)
                .when_some(question.header.clone(), |d, header| {
                    d.child(div().typeset(look::Type::Detail, window).text_color(colors.text_faint).child(header))
                })
                .child(
                    text(toggle, Text::Question, key.element(&format!("question-{i}")), &question.text, &area, window)
                        .text_color(colors.text_muted),
                )
                .children(answered(toggle, &area, i, answer, window, cx)),
        );
    }
    let scrolling = block::scrolling(&toggle.shared.selection, &id, list.test_support());
    block::frame(cx).child(scrolling).into_any_element()
}

fn answered(
    toggle: &Toggle,
    area: &ElementId,
    i: usize,
    answer: AnswerTo,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let (key, colors) = (toggle.key, look::colors(cx));
    let answer = match answer {
        AnswerTo::Said(answer) => answer,
        AnswerTo::Unknown => return None,
        AnswerTo::NotAnswered => {
            let id = key.element(&format!("not-answered-{i}"));
            let said = div().id(id).typeset(look::Type::Body, window).text_color(colors.text_faint).child(NOT_ANSWERED);
            return Some(said.test_support().into_any_element());
        }
    };
    let arrow = Icon::new(IconName::CornerDownRight)
        .flex_none()
        .mt(px(ARROW_DROP))
        .sized(look::IconSize::Regular, window)
        .text_color(colors.text_faint);
    let row = h_flex()
        .id(key.element(&format!("answer-{i}")))
        .items_start()
        .gap(look::Space::Small)
        .child(arrow)
        .child(
            text(toggle, Text::Answered, key.element(&format!("answer-{i}-text")), &answer, area, window)
                .text_color(colors.text)
                .flex_1(),
        )
        .test_support()
        .into_any_element();
    Some(row)
}

fn text(toggle: &Toggle, part: Text, id: ElementId, text: &str, area: &ElementId, window: &Window) -> Div {
    let said: SharedString = text.to_string().into();
    let (drawn, layout) = find::marked_with_layout(said.clone(), &toggle.marks(part, &said), &[], Some(area.clone()));
    let (at, area) = (place(toggle, part), area.clone());
    let plain = Plain { at, element: id, area, drawn, said: said.into(), pieces: Pieces::whole(layout) };
    div()
        .min_w_0()
        .typeset(look::Type::Body, window)
        .child(toggle.shared.texts.draw_plain(&toggle.shared.selection, plain))
}

#[cfg(test)]
mod tests {
    use client_core::Answered;
    use protocol::capability::asking::{Question, QuestionAnswer};
    use protocol::fixtures::question;

    use super::{Settled, summary};

    fn two_questions() -> Vec<Question> {
        vec![
            question("Red or blue?", &["Red", "Blue"], false),
            question("Which days?", &["Monday", "Wednesday", "Friday"], true),
        ]
    }

    fn answer(picked: &[u32], typed: Option<&str>) -> QuestionAnswer {
        QuestionAnswer { picked: picked.to_vec(), typed: typed.map(str::to_string) }
    }

    fn by_position(answers: Vec<QuestionAnswer>) -> Settled {
        Settled::Answered(Answered(answers))
    }

    #[test]
    fn the_line_says_what_was_answered_in_the_questions_order() {
        let answered = by_position(vec![answer(&[1], None), answer(&[0, 2], None)]);

        assert_eq!(summary(&two_questions(), &answered).as_deref(), Some("Blue · Monday, Friday"));
    }

    #[test]
    fn an_answer_of_several_lines_shows_its_first_on_the_line() {
        let typed = by_position(vec![answer(&[], Some("Neither\nGreen, if it's there"))]);

        assert_eq!(summary(&two_questions(), &typed).as_deref(), Some("Neither"));
    }

    #[test]
    fn the_line_leaves_out_what_was_left_out_and_says_when_nothing_was_answered() {
        let one = by_position(vec![QuestionAnswer::default(), answer(&[0], None)]);

        assert_eq!(summary(&two_questions(), &one).as_deref(), Some("Monday"));
        assert_eq!(summary(&two_questions(), &by_position(Vec::new())).as_deref(), Some("Not answered"));
        assert_eq!(summary(&two_questions(), &Settled::NotAnswered).as_deref(), Some("Not answered"));
        assert_eq!(summary(&two_questions(), &Settled::Unknown), None, "nothing, where it isn't known");
    }
}
