//! What a line has after its title, and how the parts sit beside each other.

use ::transcript::calls::lines::Counts;
use client_core::follows::APART;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, div};
use look::LineText;

use crate::find::{self, Marks};

/// How readily a summary shrinks, against 1 for the rest of a line, so it's cut off first, and a chip that gives way,
/// or code, only once it's gone.
const SUMMARY_GIVES_WAY: f32 = 1000.0;

pub(super) enum Part {
    Pill(SharedString, Marks),
    /// A chip, such as `look`'s or the one a reference is drawn as, which gives way once the summary has.
    Chip(AnyElement),
    Badge(look::Badge),
    Code(SharedString),
    Note(SharedString),
    /// A note set apart by a dot from what's before it on its row, as [`set_apart`] has it.
    SetApart(SharedString),
    /// Faint, cut off with an ellipsis where the line ends.
    Summary(SharedString),
    /// A summary that stays beside the title even in a compact layout.
    Highlight(SharedString),
    Counts(Counts),
}

/// Each part, with words beside words a word's space apart rather than a part's, so they read as one sentence.
pub(super) fn runs(parts: Vec<Part>, line_text: &LineText, cx: &App) -> Vec<AnyElement> {
    grouped(parts).into_iter().map(|run| together(run, line_text, cx)).collect()
}

/// The parts, with words beside words in one run.
pub(super) fn grouped(parts: Vec<Part>) -> Vec<Vec<Part>> {
    let mut runs: Vec<Vec<Part>> = Vec::new();
    for part in parts {
        match runs.last_mut() {
            Some(run) if part.is_words() && run.last().is_some_and(Part::is_words) => run.push(part),
            _ => runs.push(vec![part]),
        }
    }
    runs
}

/// A part on its own, or words beside each other, which give way as a summary among them does.
pub(super) fn together(mut run: Vec<Part>, line_text: &LineText, cx: &App) -> AnyElement {
    if run.len() == 1 {
        return run.remove(0).render(line_text, cx);
    }
    let gives_way = run.iter().any(|part| matches!(part, Part::Summary(_) | Part::Highlight(_)));
    h_flex()
        .gap(look::Space::XSmall)
        .min_w_0()
        .map(|words| if gives_way { words.flex_shrink(SUMMARY_GIVES_WAY) } else { words.flex_none() })
        .children(run.into_iter().map(|part| part.render(line_text, cx)))
        .into_any_element()
}

impl Part {
    /// Words, which read on into words beside them.
    fn is_words(&self) -> bool {
        matches!(self, Part::Note(_) | Part::SetApart(_) | Part::Summary(_) | Part::Highlight(_))
    }

    /// A note's words, with the dot a note set apart has where something is before it on its row.
    pub(super) fn noted(&self) -> Option<String> {
        match self {
            Part::Note(text) => Some(text.to_string()),
            Part::SetApart(text) => Some(set_apart(text, false)),
            Part::Pill(..)
            | Part::Chip(_)
            | Part::Badge(_)
            | Part::Code(_)
            | Part::Summary(_)
            | Part::Highlight(_)
            | Part::Counts(_) => None,
        }
    }

    /// As it's drawn at the start of a row, where a note set apart has nothing before it to be set apart from.
    pub(super) fn starting_a_row(self) -> Self {
        match self {
            Part::SetApart(text) => Part::Note(text),
            part @ (Part::Pill(..)
            | Part::Chip(_)
            | Part::Badge(_)
            | Part::Code(_)
            | Part::Note(_)
            | Part::Summary(_)
            | Part::Highlight(_)
            | Part::Counts(_)) => part,
        }
    }

    /// What stays on the title's row when space is tight.
    pub(super) fn beside_title(&self) -> bool {
        matches!(self, Part::Pill(..) | Part::Chip(_) | Part::Badge(_) | Part::Highlight(_))
    }

    /// Code, a note, a summary and counts go on the title's baseline. A pill and a chip are shapes, so they're centred.
    pub(super) fn render(self, line_text: &LineText, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        match self {
            Part::Pill(text, marks) => {
                look::pill(look::PillKind::Plain, find::marked(text, &marks, &[], None)).into_any_element()
            }
            Part::Chip(chip) => chip,
            Part::Badge(badge) => badge.into_any_element(),
            Part::Code(text) => line_text
                .code
                .set(div().min_w_0().overflow_hidden().text_ellipsis().text_color(colors.text_faint).child(text))
                .into_any_element(),
            Part::Note(text) => {
                line_text.body.set(div().flex_none().text_color(colors.text_faint).child(text)).into_any_element()
            }
            Part::SetApart(text) => line_text
                .body
                .set(div().flex_none().text_color(colors.text_faint).child(set_apart(&text, false)))
                .into_any_element(),
            Part::Summary(text) | Part::Highlight(text) => line_text
                .body
                .set(
                    div()
                        .flex_shrink(SUMMARY_GIVES_WAY)
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(colors.text_faint)
                        .child(text),
                )
                .into_any_element(),
            Part::Counts(Counts { added, removed }) => {
                look::lines_changed(look::LinesKind::Plain, added, removed).placed(&line_text.code).into_any_element()
            }
        }
    }
}

/// Words set apart by a dot from what's before them on their row, which those starting a row don't need.
pub(in crate::rows) fn set_apart(text: &str, starts_its_row: bool) -> String {
    if starts_its_row { text.to_string() } else { format!("{APART}{text}") }
}
