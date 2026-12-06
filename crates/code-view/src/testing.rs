//! A viewer in a test window, showing lines.

use std::fmt::Write as _;
use std::ops::Range;

use gpui_kit::base::input::EditorState;
use gpui_kit::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};

use crate::{CodeView, Colours, Lines};

/// The keys that move the caret to the first line and the last, as each platform has them.
pub(crate) const TO_THE_FIRST_LINE: &str = if cfg!(target_os = "macos") { "cmd-up" } else { "ctrl-home" };
pub(crate) const TO_THE_LAST_LINE: &str = if cfg!(target_os = "macos") { "cmd-down" } else { "ctrl-end" };

/// `count` numbered lines, far more than the window shows when it's 200.
pub(crate) fn numbered(count: usize) -> String {
    (0..count).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n}");
        text
    })
}

/// Each line of `text`, as wider than the window as a long line of code.
pub(crate) fn widened(text: &str) -> String {
    let more = "x".repeat(400);
    text.lines().fold(String::new(), |mut text, line| {
        _ = writeln!(text, "{line} {more}");
        text
    })
}

/// A viewer showing `text` uncoloured, drawn, with the keyboard on its lines.
pub(crate) fn showing<'a>(cx: &'a mut TestAppContext, text: &str) -> (Entity<CodeView>, &'a mut VisualTestContext) {
    showing_lines(cx, Lines::new(text.to_string(), Colours::Plain))
}

pub(crate) fn showing_lines(cx: &mut TestAppContext, lines: Lines) -> (Entity<CodeView>, &mut VisualTestContext) {
    let (view, cx) = showing_nothing(cx);
    view.update_in(cx, |view, window, cx| {
        view.show(lines, window, cx);
        window.focus(&view.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    (view, cx)
}

/// A viewer in a window, with nothing shown yet.
pub(crate) fn showing_nothing(cx: &mut TestAppContext) -> (Entity<CodeView>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(cx);
    });
    cx.add_window_view(CodeView::new)
}

/// Whether any of the first `len` bytes it shows are in a colour, as its highlighter gives them to the editor.
pub(crate) fn in_colour(view: &Entity<CodeView>, cx: &VisualTestContext, len: usize) -> bool {
    cx.read_entity(view, |view, _| {
        view.sides[0].coloured.borrow().styles(&(0..len)).iter().any(|(_, style)| style.color.is_some())
    })
}

pub(crate) fn editor(view: &Entity<CodeView>, cx: &VisualTestContext) -> Entity<EditorState> {
    cx.read_entity(view, |view, _| view.sides[0].editor.clone())
}

/// The editor's line the caret is on.
pub(crate) fn caret_line(view: &Entity<CodeView>, cx: &VisualTestContext) -> usize {
    cx.read_entity(&editor(view, cx), |editor, _| editor.cursor_position().line as usize)
}

/// The first line in view.
pub(crate) fn top_line(view: &Entity<CodeView>, cx: &VisualTestContext) -> usize {
    in_view(view, cx).start
}

/// The lines in view, as last drawn.
pub(crate) fn in_view(view: &Entity<CodeView>, cx: &VisualTestContext) -> Range<usize> {
    cx.read_entity(&editor(view, cx), |editor, _| editor.visible_row_range().unwrap())
}
