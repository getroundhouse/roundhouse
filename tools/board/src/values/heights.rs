use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{BarSize, ButtonKind, ControlSize, Lined as _, RowSize, Space, Type, Typeset as _};

use super::table::{Columns, here};

const BAND_WIDTH: f32 = 260.0;

/// Its samples a band and the room after it, and its rows taller than the tallest, with room.
fn columns(window: &Window) -> Columns {
    Columns { name: 110.0, sample: BAND_WIDTH + 12.0, written: 48.0, row: here(56.0, 72.0, window) }
}

struct Sample {
    name: String,
    tall: String,
    height: Pixels,
    edge: bool,
    kind: Type,
    button: ControlSize,
}

fn samples(window: &Window) -> Vec<Sample> {
    let bars = BarSize::ALL.iter().map(|&bar| {
        let [name, desk, handheld] = bar.written();
        let (kind, button) = match bar {
            BarSize::Small => (Type::Detail, ControlSize::Small),
            BarSize::Regular => (Type::Body, ControlSize::Regular),
        };
        let tall = here(desk, handheld, window);
        Sample { name: format!("{name} bar"), tall, height: bar.height(window), edge: true, kind, button }
    });
    let rows = RowSize::ALL.iter().map(|&row| {
        let [name, desk, handheld] = row.written();
        let (tall, kind, button) = (here(desk, handheld, window), Type::Body, ControlSize::Small);
        Sample { name: format!("{name} row"), tall, height: row.height(window), edge: false, kind, button }
    });
    bars.chain(rows).collect()
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let columns = columns(window);
    let row = |Sample { name, tall, height, edge, kind, button }: Sample| {
        let button = match button {
            ControlSize::Small => look::icon_button(name.clone(), ButtonKind::Outlined, button, IconName::Plus),
            ControlSize::Regular | ControlSize::Large => {
                look::button(name.clone(), ButtonKind::Outlined, button, "Add")
            }
        };
        let band = h_flex()
            .w(px(BAND_WIDTH))
            .h(height)
            .pl(Space::Medium)
            .pr(Space::XSmall)
            .bg(colors.raised)
            .when(edge, |band| band.line_under(cx))
            .typeset(kind, window)
            .child(div().flex_1().child("What it says"))
            .child(button);
        columns.row(name, div().w(px(columns.sample)).flex_none().child(band), tall, window, cx)
    };
    columns.of(samples(window).into_iter().map(row), cx)
}
