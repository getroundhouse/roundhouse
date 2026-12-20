use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Corner, Shaped as _, Space};

use super::table::Columns;

const BLOCK: f32 = 32.0;
/// Its samples wide enough for two blocks and the largest step between them.
const COLUMNS: Columns = Columns { name: 90.0, sample: 140.0, written: 50.0, row: 48.0 };

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let block = || div().size(px(BLOCK)).corners(Corner::Glyph).bg(colors.raised);
    let row = |&space: &Space| {
        let [name, room] = space.written();
        COLUMNS.row(name, h_flex().w(px(COLUMNS.sample)).gap(space).child(block()).child(block()), room, window, cx)
    };
    COLUMNS.of(Space::ALL.iter().map(row), cx)
}
