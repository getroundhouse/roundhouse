//! The rows most values are set out in: a name, a sample of it and what it's written as.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{Lined as _, Reach, Type, Typeset as _};

/// How wide a row's name, its sample and what's written are, and how tall the row.
pub(super) struct Columns {
    pub(super) name: f32,
    pub(super) sample: f32,
    pub(super) written: f32,
    pub(super) row: f32,
}

impl Columns {
    /// `sample` is as wide as its column.
    pub(super) fn row(
        &self,
        name: impl Into<SharedString>,
        sample: impl IntoElement,
        written: impl Into<SharedString>,
        window: &Window,
        cx: &App,
    ) -> Div {
        self.row_as_tall_as(self.row, name, sample, written, window, cx)
    }

    /// For a sample that needs more room than a row has.
    pub(super) fn row_as_tall_as(
        &self,
        tall: f32,
        name: impl Into<SharedString>,
        sample: impl IntoElement,
        written: impl Into<SharedString>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let colors = look::colors(cx);
        let detail = |width: f32| div().w(px(width)).flex_none().typeset(Type::Detail, window);
        h_flex()
            .h(px(tall))
            .line_under(cx)
            .child(detail(self.name).text_color(colors.text_muted).child(name.into()))
            .child(sample)
            .child(detail(self.written).text_color(colors.text_faint).child(written.into()))
    }

    /// The rows one under another, as wide as the three columns.
    pub(super) fn of(&self, rows: impl IntoIterator<Item = Div>, cx: &App) -> Div {
        v_flex().w(px(self.name + self.sample + self.written)).text_color(look::colors(cx).text).children(rows)
    }
}

/// `desk` or `handheld`, as the reach it's drawn for is.
pub(super) fn here<T>(desk: T, handheld: T, window: &Window) -> T {
    match Reach::of(window) {
        Reach::Desk => desk,
        Reach::Handheld => handheld,
    }
}
