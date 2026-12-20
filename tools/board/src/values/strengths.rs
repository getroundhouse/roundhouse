use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Corner, Shaped as _, Space, Strength};

use super::table::Columns;

const SWATCH: f32 = 24.0;
/// Its samples wide enough for a swatch of each role and the room between them.
const COLUMNS: Columns = Columns { name: 90.0, sample: 140.0, written: 50.0, row: 40.0 };

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let roles = [colors.text, colors.brand, colors.needs_you, colors.stopped, colors.added];
    let swatch = move |strength: Strength, role| div().size(px(SWATCH)).corners(Corner::Glyph).bg(strength.of(role));
    let row = |&strength: &Strength| {
        let [name, share] = strength.written();
        let swatches = roles.map(|role| swatch(strength, role));
        COLUMNS.row(name, h_flex().w(px(COLUMNS.sample)).gap(Space::XSmall).children(swatches), share, window, cx)
    };
    COLUMNS.of(Strength::ALL.iter().map(row), cx)
}
