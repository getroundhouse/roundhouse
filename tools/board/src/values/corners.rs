use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Corner, Shaped as _};

use super::table::Columns;

/// Big enough that the roundest corner is plain, and the least still shows.
const SQUARE: f32 = 40.0;
const COLUMNS: Columns = Columns { name: 130.0, sample: 90.0, written: 60.0, row: 56.0 };

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let row = |&corner: &Corner| {
        let [name, radius] = corner.written();
        let square = div()
            .size(px(SQUARE))
            .corners(corner)
            .border(look::EDGE)
            .border_color(colors.control_edge)
            .bg(colors.raised);
        COLUMNS.row(name, div().w(px(COLUMNS.sample)).child(square), radius, window, cx)
    };
    COLUMNS.of(Corner::ALL.iter().map(row), cx)
}
