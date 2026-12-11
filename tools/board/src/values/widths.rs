use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Corner, Shaped as _, Width};

use super::table::Columns;

/// How many pixels of a sample stand for a rem, and the rems its line runs to, so the widest's start, 64 rems, is well
/// inside it.
const PER_REM: f32 = 3.0;
const LINE: f32 = 80.0;
const COLUMNS: Columns = Columns { name: 90.0, sample: 260.0, written: 150.0, row: 40.0 };

/// Each width as a band along a line of rems, from its narrowest to the next width's, written in rems and in the
/// points of the reach it's drawn at.
pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let row = |(index, &width): (usize, &Width)| {
        let from = width.narrowest();
        let to = Width::ALL.get(index + 1).map_or(LINE, |next| next.narrowest().0);
        let band = div().w(px((to - from.0) * PER_REM)).h(px(12.0)).corners(Corner::Glyph).bg(colors.raised);
        let sample = h_flex().w(px(COLUMNS.sample)).pl(px(from.0 * PER_REM)).child(band);
        let points = from.to_pixels(window.rem_size());
        let written = match width {
            Width::Compact => "from the narrowest".to_string(),
            Width::Regular | Width::Wide => format!("from {} rems, {:.0}pt", from.0, points / px(1.0)),
        };
        COLUMNS.row(width.name(), sample, written, window, cx)
    };
    COLUMNS.of(Width::ALL.iter().enumerate().map(row), cx)
}
