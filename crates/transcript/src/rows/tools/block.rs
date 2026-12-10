use std::borrow::Cow;

use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Div, ElementId, HighlightStyle, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, TestSupportExt as _, Window, div, px,
};
use look::{Shaped as _, Typeset as _};

use super::Toggle;
use super::highlight::spans;
use crate::attachments::{self, Carried};
use crate::find::{self, Part, marked};
use crate::log_block::{self, LogBlock, LogText};
use crate::rows::text::place;
use crate::rows::written;
use crate::scroll_area::ScrollArea;
use crate::selection::{Pieces, Selection};
use crate::texts::Plain;

/// Above this, output goes through [`LogBlock`], which can hold anything but has no text selection yet.
const LOG_BLOCK_ABOVE: usize = 16 * 1024;
/// About a dozen lines.
pub(super) const MAX_HEIGHT: f32 = 236.0;
/// The gap between lines, about a fifth of a line, so a line that wraps reads as one.
const LINE_GAP: look::Space = look::Space::XSmall;
/// Each line is one text, which costs about 3 µs on every frame its row is on screen, so a longer log is drawn
/// as one text.
const SPACED_UP_TO: usize = 200;

/// The frame a call's block is drawn in, on the column's left edge with the call's icon, as everything in the
/// transcript is.
pub(in crate::rows) fn frame(cx: &App) -> Div {
    let colors = look::colors(cx);
    div()
        .mt(look::Space::XSmall)
        .mb(look::Space::Small)
        .flex()
        .flex_col()
        .corners(look::Corner::Card)
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
        .overflow_hidden()
}

pub(in crate::rows) fn separator() -> look::Line {
    look::line()
}

/// A word, so a detail rather than code.
pub(in crate::rows) fn label(text: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    let text: SharedString = text.into();
    faint(cx).typeset(look::Type::Detail, window).child(text)
}

/// A label find marks its matches in, drawn in the code font, since it's what you'd copy or type.
pub(super) fn found_label(toggle: &Toggle, part: Part, text: &str, window: &Window, cx: &App) -> Div {
    faint(cx).typeset_code(window, cx).child(marked(text.to_string().into(), &toggle.marks(part, text), &[], None))
}

fn faint(cx: &App) -> Div {
    div().px(look::Space::Medium).pt(look::Space::Small).text_color(look::colors(cx).text_faint)
}

/// A short output without the blank lines at its end, and a long one with every line cut short where [`LogBlock`] cuts
/// it.
pub(in crate::rows) fn output_text(text: &str) -> Cow<'_, str> {
    if text.len() > LOG_BLOCK_ABOVE { log_block::shown(text) } else { Cow::Borrowed(text.trim_end()) }
}

pub(in crate::rows) fn output(
    toggle: &Toggle,
    part: Part,
    text: &str,
    color: Hsla,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = part.element(toggle.key);
    let area = scroll_id(&id);
    let shown = output_text(text);
    let marks = toggle.marks(part, &shown);
    let drags = &toggle.shared.selection;
    if text.len() > LOG_BLOCK_ABOVE {
        let font = look::Type::Code.family(cx);
        let log = LogBlock { log: LogText::new(&shown), color, font, marks, area: Some(area) };
        return scrolling(drags, &id, printed(&id, log.into_any_element(), color, window, cx)).into_any_element();
    }
    let said: SharedString = shown.into_owned().into();
    let (drawn, layout) = find::marked_with_layout(said.clone(), &marks, &[], Some(area));
    let selectable = selectable(toggle, part, &id, printed(&id, drawn, color, window, cx), said, Pieces::whole(layout));
    scrolling(drags, &id, selectable).into_any_element()
}

/// Draws `text` line by line, with a little space between its lines, so one too long for the block reads as one where
/// it wraps. Past [`SPACED_UP_TO`] lines, it's drawn as any output is.
pub(super) fn lines(toggle: &Toggle, part: Part, text: &str, window: &Window, cx: &App) -> AnyElement {
    let color = look::colors(cx).text;
    let Some(runs) = spaced(text) else { return output(toggle, part, text, color, window, cx) };
    let id = part.element(toggle.key);
    // Its runs a line apart are what [`output_text`] draws of it, which its matches are found in. Nothing found has a
    // line break in it, so no match runs from one line into the next.
    let said: SharedString = output_text(text).into_owned().into();
    let (marks, area) = (toggle.marks(part, &said), scroll_id(&id));
    let mut lines = Vec::new();
    let pieces = Pieces::lines(runs, |within, run| {
        let marks = marks.within(within.start, within.end);
        let (line, layout) = find::marked_with_layout(run.to_string().into(), &marks, &[], Some(area.clone()));
        lines.push(line);
        layout
    });
    let lines = v_flex().id(ElementId::from((id.clone(), "lines"))).gap(LINE_GAP).children(lines);
    let selectable = selectable(
        toggle,
        part,
        &id,
        printed(&id, lines.test_support().into_any_element(), color, window, cx),
        said,
        pieces,
    );
    scrolling(&toggle.shared.selection, &id, selectable).into_any_element()
}

/// All of what `drawn` takes up is selectable, such as the space a block gives what came back, so a press beside a
/// line, or above the first, is on it.
pub(super) fn selectable(
    toggle: &Toggle,
    part: Part,
    id: &ElementId,
    drawn: AnyElement,
    said: SharedString,
    pieces: Pieces,
) -> AnyElement {
    let (at, element, area) = (place(toggle, part), ElementId::from((id.clone(), "text")), scroll_id(id));
    toggle.shared.texts.draw_plain(&toggle.shared.selection, Plain { at, element, area, drawn, said, pieces })
}

fn printed(id: &ElementId, body: AnyElement, color: Hsla, window: &Window, cx: &App) -> AnyElement {
    div()
        .id(id.clone())
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .typeset_code(window, cx)
        .line_height(look::CodeLines::Chat.height(window))
        .text_color(color)
        .child(body)
        .test_support()
        .into_any_element()
}

/// A text too long is turned away before it's read line by line, since this is asked on every frame its call is open.
fn spaced(text: &str) -> Option<Vec<&str>> {
    if text.len() > LOG_BLOCK_ABOVE {
        return None;
    }
    let runs = runs(text.trim_end());
    (runs.len() <= SPACED_UP_TO).then_some(runs)
}

/// Each with the blank lines that follow it, and the first with any before it, so only a text that's all blank has a
/// run with nothing in it.
fn runs(text: &str) -> Vec<&str> {
    let (mut runs, mut start, mut at) = (Vec::new(), 0, 0);
    for line in text.split_inclusive('\n') {
        if !line.trim().is_empty() && !text[start..at].trim().is_empty() {
            // Without the newline that ends it, which would draw an empty line under it.
            runs.push(&text[start..at - 1]);
            start = at;
        }
        at += line.len();
    }
    runs.push(&text[start..]);
    runs
}

pub(in crate::rows) fn images(images: &[Carried], window: &Window, cx: &App) -> AnyElement {
    v_flex()
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .gap(look::Space::Small)
        .children(images.iter().map(|image| attachments::whole(image, window, cx)))
        .into_any_element()
}

/// Its matches are found in the code, not the prompt.
pub(super) fn code(
    toggle: &Toggle,
    part: Part,
    language: &str,
    prompt: &str,
    text: &str,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let id = part.element(toggle.key);
    let body: SharedString = code_text(text).to_string().into();
    let spans = spans(language, &body);
    let marks = toggle.marks(part, &body);
    let shown: SharedString = format!("{prompt}{body}").into();
    let faint = HighlightStyle { color: Some(colors.text_faint), ..HighlightStyle::default() };
    let at = prompt.len();
    let styles: Vec<(std::ops::Range<usize>, HighlightStyle)> = (!prompt.is_empty())
        .then_some((0..at, faint))
        .into_iter()
        .chain(spans.iter().map(|(range, style)| (range.start + at..range.end + at, *style)))
        .collect();
    let part = div()
        .id(id.clone())
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .typeset_code(window, cx)
        .text_color(colors.text)
        .child(marked(shown, &marks.moved(at), &styles, Some(scroll_id(&id))))
        .test_support();
    scrolling(&toggle.shared.selection, &id, part).into_any_element()
}

pub(in crate::rows) fn code_text(text: &str) -> &str {
    text.trim_end()
}

pub(super) fn prose(toggle: &Toggle, part: Part, text: &str, window: &Window) -> AnyElement {
    let id = part.element(toggle.key);
    let view = written(toggle, part, text, Some(scroll_id(&id)), crate::texts::Draws::default());
    let shown = div()
        .id(id.clone())
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .typeset(look::Type::Body, window)
        .child(view)
        .test_support();
    scrolling(&toggle.shared.selection, &id, shown).into_any_element()
}

/// The area's ID comes from the part's, so each block keeps its own place. At either end of the part, and over a part
/// that fits, the wheel scrolls the transcript instead.
pub(in crate::rows) fn scrolling(drags: &Selection, id: &ElementId, part: impl IntoElement) -> ScrollArea {
    ScrollArea::new(scroll_id(id), px(MAX_HEIGHT), part, drags)
}

pub(in crate::rows) fn scroll_id(id: &ElementId) -> ElementId {
    ElementId::from((id.clone(), "scroll"))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::{SPACED_UP_TO, output_text, runs, spaced};

    #[test]
    fn short_output_is_drawn_without_its_blank_end() {
        assert_eq!(output_text("ok\n\n"), "ok");
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn output_drawn_from_its_runs_is_the_output_again(text in "[a \t\r\n]{0,40}") {
            let drawn = runs(&text);

            prop_assert_eq!(drawn.join("\n"), text.clone());
            prop_assert!(drawn.iter().all(|run| !run.trim().is_empty()) || text.trim().is_empty());
        }
    }

    #[test]
    fn each_line_of_output_keeps_the_blank_lines_after_it() {
        assert_eq!(runs("one\ntwo"), ["one", "two"]);
        assert_eq!(runs("one\n\n  \ntwo\nthree"), ["one\n\n  ", "two", "three"]);
        assert_eq!(runs("\n\none\ntwo"), ["\n\none", "two"], "the first takes any blank lines before it");
        assert_eq!(runs("   Compiling\n    Finished"), ["   Compiling", "    Finished"]);
    }

    #[test]
    fn output_is_drawn_a_line_at_a_time_only_while_it_s_short() {
        let lines = |count: usize| (1..=count).map(|n| n.to_string()).collect::<Vec<_>>().join("\n");

        assert!(spaced(&lines(SPACED_UP_TO)).is_some());
        assert!(spaced(&lines(SPACED_UP_TO + 1)).is_none(), "a long log is drawn as one text");
        assert!(spaced(&"x".repeat(20 * 1024)).is_none(), "and so is a long line");
    }
}
