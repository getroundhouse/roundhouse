//! The narrow column beside the changed files. The base has no highlight, even when it is another PR.
use client_core::comparison::Highlight;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{Corner, EDGE, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Strength, Type, Typeset as _};

pub(super) const SIZE: RowSize = RowSize::Small;

// Checkout at 11 points leaves seven points on each side.
pub(super) const WIDTH: Pixels = px(64.0);

pub(super) fn checkout(window: &Window, cx: &App) -> Div {
    h_flex()
        .w_full()
        .flex_none()
        .justify_center()
        .typeset(Type::Detail, window)
        .text_size(Type::Detail.size(window) - px(1.0))
        .h(Type::Detail.default_lines(window))
        .text_color(look::colors(cx).current)
        .child("Checkout")
}

pub(super) struct Row {
    pub(super) name: String,
    pub(super) icon: Icon,
    pub(super) position: usize,
    pub(super) top: usize,
    pub(super) selection: Highlight,
}

impl Row {
    pub(super) fn draw(self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let line = |show| div().flex_1().w(EDGE).when(show, |d| d.bg(colors.text_faint));
        let node = v_flex()
            .h_full()
            .items_center()
            .gap(px(2.0))
            .child(line(self.position < self.top))
            .child(self.icon.sized(IconSize::Small, window))
            .child(line(self.position > 0));
        let background = match self.selection {
            Highlight::Outside => None,
            Highlight::Included => Some(Strength::Soft),
            Highlight::Tip => Some(Strength::Strong),
        };
        let name = div()
            .min_w_0()
            .truncate()
            .pl(Space::XSmall)
            .when(matches!(self.selection, Highlight::Tip), look::Typeset::emphasis)
            .when_some(background, |d, strength| {
                d.pr(Space::XSmall)
                    .corners(Corner::InlineControl)
                    .text_color(colors.text)
                    .bg(strength.of(colors.current))
            })
            .child(self.name);
        h_flex().w_full().h(SIZE.height(window)).pl(Space::Small).gap(Space::XSmall).child(node).child(name)
    }
}
