use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Space, Type, Typeset as _};

use super::table::{Columns, here};

/// Wide enough for three of the largest, apart.
const ALONE_WIDTH: f32 = 90.0;
/// Wide enough for the longest of the icons beside text.
const BESIDE_WIDTH: f32 = 150.0;
const COLUMNS: Columns = Columns { name: 90.0, sample: ALONE_WIDTH + BESIDE_WIDTH, written: 50.0, row: 48.0 };

fn beside(size: IconSize) -> (IconName, &'static str, Type) {
    match size {
        IconSize::Small => (IconName::Check, "Up to date", Type::Detail),
        IconSize::Regular => (IconName::TriangleAlert, "Ends in 9 days", Type::Body),
        IconSize::Large => (IconName::Bot, "Explore", Type::Body),
    }
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let row = |&icon: &IconSize| {
        let [name, desk, handheld] = icon.written();
        // Each in a place as wide as the largest, so the icons are in columns down the rows.
        let boxed = |name: IconName| {
            let drawn = div().bg(colors.raised).child(Icon::new(name).sized(icon, window));
            div().w(IconSize::Large.size(window)).flex().justify_center().child(drawn)
        };
        let alone = h_flex()
            .w(px(ALONE_WIDTH))
            .flex_none()
            .gap(Space::Small)
            .children([IconName::Check, IconName::Folder, IconName::Close].map(boxed));
        let (beside_it, words, kind) = beside(icon);
        let beside = h_flex()
            .w(px(BESIDE_WIDTH))
            .flex_none()
            .gap(Space::Small)
            .typeset(kind, window)
            .text_color(colors.text_muted)
            .child(Icon::new(beside_it).sized(icon, window))
            .child(words);
        COLUMNS.row(name, h_flex().child(alone).child(beside), here(desk, handheld, window), window, cx)
    };
    COLUMNS.of(IconSize::ALL.iter().map(row), cx)
}
