//! The lines a file link led to. Their tint and bar last until the person moves on or presses Escape.

use std::num::NonZeroU32;
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;

use gpui_kit::base::input::{LineDecoration, LineDecorationCollection, LineDecorationProvider, RopeExt as _};
use gpui_kit::{App, Context, IntoElement as _, Styled as _, Subscription, div};

use super::CodeView;
use super::side::Side;
use crate::LineControl;

pub(super) struct LinkedLines {
    rows: Range<usize>,
    tint: LineDecorationCollection,
    _movement: Subscription,
}

impl CodeView {
    /// The caret while it's on screen, or the first visible row after scrolling away.
    pub fn place(&self, cx: &App) -> usize {
        let caret = self.sides[self.focused].editor.read(cx).cursor_position().line as usize;
        self.in_view(cx).filter(|rows| !rows.contains(&caret)).map_or(caret, |rows| rows.start)
    }

    /// Shows a one-based, inclusive range with the caret on its first line and no text selected.
    pub fn show_lines(&mut self, lines: RangeInclusive<NonZeroU32>, cx: &mut Context<Self>) {
        self.clear_link(cx);
        let (first, last) = lines.into_inner();
        let row = usize::try_from(first.get() - 1).unwrap_or(usize::MAX);
        let end = usize::try_from(last.get()).unwrap_or(usize::MAX);
        let editor = &self.sides[self.focused].editor;
        let mark = editor.update(cx, |editor, cx| {
            let start = editor.text().line_start_offset(row);
            editor.set_selected_range(start..start, cx);
            // A stale link can extend past the file or miss it entirely.
            let rows = row..end.min(editor.text().lines_len());
            if rows.is_empty() {
                return None;
            }
            editor.scroll_to_line_at(row, 0.2, cx);
            let tint = editor.create_line_decorations_collection(Rc::new(Tint(rows.clone())), cx);
            Some((start, rows, tint))
        });
        let Some((start, rows, tint)) = mark else { return };
        let movement = cx.observe(editor, move |view, editor, cx| {
            if editor.read(cx).selected_range() != (start..start) {
                view.clear_link(cx);
            }
        });
        self.linked = Some(LinkedLines { rows, tint, _movement: movement });
        cx.notify();
    }

    /// The zero-based rows covered by the current mark.
    #[cfg(any(test, feature = "testing"))]
    pub fn marked(&self) -> Option<Range<usize>> {
        self.linked.as_ref().map(|link| link.rows.clone())
    }

    /// Clears the mark, leaving the caret where it is.
    pub fn clear_link(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.linked.take() {
            link.tint.dispose(cx);
            cx.notify();
        }
    }
}

impl LinkedLines {
    pub(super) fn bar(&self, side: &Side) -> LineControl {
        let rows = self.rows.clone();
        let editor = side.editor.clone();
        Rc::new(move |_, row, _, _, cx| {
            if !rows.contains(&row) {
                return None;
            }
            let height = editor.read(cx).row_bounds(row)?.size.height;
            Some(div().w(look::TAB_LINE).h(height).bg(look::colors(cx).brand).into_any_element())
        })
    }
}

struct Tint(Range<usize>);

impl LineDecorationProvider for Tint {
    fn line_decorations(&self, visible: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let tint = look::Strength::Soft.of(look::colors(cx).brand);
        (self.0.start.max(visible.start)..self.0.end.min(visible.end))
            .map(|row| LineDecoration::new(row).with_background(tint))
            .collect()
    }
}
