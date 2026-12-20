use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, Space};

use super::table::{Columns, here};

/// Its samples wide enough for the three buttons of the largest size, apart, and what's written on one line.
fn columns(window: &Window) -> Columns {
    Columns {
        name: 90.0,
        sample: here(260.0, 280.0, window),
        written: here(150.0, 200.0, window),
        row: here(56.0, 60.0, window),
    }
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let columns = columns(window);
    let row = |&control: &ControlSize| {
        let [name, desk, padding, kind, handheld] = control.written();
        let height = here(desk, handheld, window);
        let id = |what: &str| format!("{control:?}-{what}");
        let words = look::button(id("words"), ButtonKind::Outlined, control, "Add").icon(IconName::Plus);
        let main = look::button(id("main"), ButtonKind::Main, control, "Create");
        let square = look::icon_button(id("square"), ButtonKind::Outlined, control, IconName::Close);
        let sample =
            h_flex().w(px(columns.sample)).flex_none().gap(Space::Medium).child(words).child(main).child(square);
        columns.row(name, sample, format!("{height} · {padding} beside · {kind}"), window, cx)
    };
    columns.of(ControlSize::ALL.iter().map(row), cx)
}
