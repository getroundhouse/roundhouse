//! Select the same source lines as a file link for the board.

use std::ops::Range;

use gpui_kit::Context;
use gpui_kit::base::input::RopeExt as _;

use crate::CodeView;

impl CodeView {
    pub fn select_source(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        self.sides[0].editor.update(cx, |editor, cx| {
            let start = editor.text().line_start_offset(rows.start);
            let end = editor.text().line_end_offset(rows.end - 1);
            editor.set_selected_range(start..end, cx);
            editor.scroll_to_line_at(rows.start, 0.2, cx);
        });
    }
}
