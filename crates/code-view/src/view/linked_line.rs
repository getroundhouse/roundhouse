//! The line a file link led to. Its tint and bar last until the person moves on or presses Escape.

use std::num::NonZeroU32;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{LineDecoration, LineDecorationCollection, LineDecorationProvider, RopeExt as _};
use gpui_kit::{App, Context, IntoElement as _, Styled as _, Subscription, div};

use super::CodeView;
use crate::LineControl;

pub(super) struct LinkedLine {
    pub(super) row: usize,
    tint: LineDecorationCollection,
    _movement: Subscription,
}

impl CodeView {
    /// The caret while it's on screen, or the first visible row after scrolling away.
    pub fn place(&self, cx: &App) -> usize {
        let caret = self.sides[self.focused].editor.read(cx).cursor_position().line as usize;
        self.in_view(cx).filter(|rows| !rows.contains(&caret)).map_or(caret, |rows| rows.start)
    }

    /// Places the caret at the start of a source line, counting from one, and marks it without selecting text.
    pub fn show_line(&mut self, line: NonZeroU32, cx: &mut Context<Self>) {
        self.clear_link(cx);
        let row = usize::try_from(line.get() - 1).unwrap_or(usize::MAX);
        let editor = &self.sides[self.focused].editor;
        let mark = editor.update(cx, |editor, cx| {
            let start = editor.text().line_start_offset(row);
            editor.set_selected_range(start..start, cx);
            // A stale link still goes to the end of the file, but there's no such line to mark.
            if row >= editor.text().lines_len() {
                return None;
            }
            editor.scroll_to_line_at(row, 0.2, cx);
            let tint = editor.create_line_decorations_collection(Rc::new(Tint(row)), cx);
            Some((start, tint))
        });
        let Some((start, tint)) = mark else { return };
        let movement = cx.observe(editor, move |view, editor, cx| {
            if editor.read(cx).selected_range() != (start..start) {
                view.clear_link(cx);
            }
        });
        self.linked = Some(LinkedLine { row, tint, _movement: movement });
        cx.notify();
    }

    /// The row the mark is on, while there is one.
    pub fn marked(&self) -> Option<usize> {
        self.linked.as_ref().map(|link| link.row)
    }

    /// Takes the mark off the line, leaving the caret where it is.
    pub fn clear_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.linked.take() {
            link.tint.dispose(cx);
            cx.notify();
        }
    }
}

impl LinkedLine {
    pub(super) fn bar(&self) -> LineControl {
        let row = self.row;
        Rc::new(move |_, line, _, _, cx| {
            (line == row).then(|| div().w(look::TAB_LINE).h_full().bg(look::colors(cx).brand).into_any_element())
        })
    }
}

struct Tint(usize);

impl LineDecorationProvider for Tint {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        if !rows.contains(&self.0) {
            return Vec::new();
        }
        let tint = look::Strength::Soft.of(look::colors(cx).brand);
        vec![LineDecoration::new(self.0).with_background(tint)]
    }
}
