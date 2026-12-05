use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{EditorState, Spacer, SpacerProvider};
use gpui_kit::{App, Context, Pixels, Window};

use crate::style::paddings;

/// Blank rows above the first line while the find bar shows, as many as the bar covers, so the first lines can scroll
/// out from under it, as an editor's find makes room at the top. A match brought into view keeps as many rows above it.
struct RoomAbove {
    rows: usize,
}

impl SpacerProvider for RoomAbove {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        if lines.contains(&0) { vec![Spacer::above(0, self.rows)] } else { Vec::new() }
    }
}

/// How many of the lines the find bar covers at the top, and how tall they are.
fn under_the_bar() -> (usize, Pixels) {
    let line = look::CodeLines::File.height();
    let (mut rows, mut covered) = (0, paddings().top);
    while covered < look::FindBar::bottom() {
        (rows, covered) = (rows + 1, covered + line);
    }
    (rows, covered - paddings().top)
}

/// Makes room above the first line for the find bar. Scrolled down, the lines stay where they are on screen, and at
/// the top, the room shows above them.
pub(super) fn make(editor: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
    let (rows, height) = under_the_bar();
    let top = editor.scroll_y_f64();
    editor.set_spacer_provider(Some(Rc::new(RoomAbove { rows })), cx);
    editor.set_cursor_surrounding_lines(Some(rows), window, cx);
    if top < 0. {
        editor.set_scroll_y_f64(top - f64::from(f32::from(height)), cx);
    }
}

/// Takes the room away as the bar closes, leaving the lines where they are on screen if they can stay.
pub(super) fn take_away(editor: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
    let (_, height) = under_the_bar();
    let top = editor.scroll_y_f64();
    editor.set_spacer_provider(None, cx);
    editor.set_cursor_surrounding_lines(None, window, cx);
    editor.set_scroll_y_f64((top + f64::from(f32::from(height))).min(0.), cx);
}
