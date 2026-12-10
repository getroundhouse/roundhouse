use gpui_kit::{Pixels, Window};

use crate::style::paddings;

/// How many of the lines the find bar covers at the top, so as many blank rows above the first line let the first
/// lines scroll out from under it, as an editor's find makes room at the top. A match brought into view keeps as many
/// rows above it.
pub(crate) fn under_the_bar(window: &Window) -> usize {
    let line = look::CodeLines::File.height(window);
    let (mut rows, mut covered): (usize, Pixels) = (0, paddings().top);
    while covered < look::FindBar::bottom() {
        (rows, covered) = (rows + 1, covered + line);
    }
    rows
}
