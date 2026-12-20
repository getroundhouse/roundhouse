//! Repeated calls and background work open under the same line, starting beneath the header icon.
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{Size, Space};

pub(crate) fn expanded_rows(window: &Window, cx: &App) -> Div {
    segment(true, true, window, cx).gap(Space::XSmall)
}

/// Calls can span separate log rows. Each draws the line through the gap to the next call.
pub(super) fn segment(first: bool, last: bool, window: &Window, cx: &App) -> Div {
    let mark = Size::Inline.width(window);
    let line = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(mark / 2.0)
        .w(Space::Small)
        .border_l(look::EDGE)
        .when(first, |d| d.top(-Space::XSmall.size()))
        .when(last, |d| d.bottom(Space::XSmall).border_b(look::EDGE))
        .border_color(look::colors(cx).edge);
    v_flex().relative().pl(mark + Space::Small.size()).child(line).when(!last, |d| d.pb(Space::XSmall))
}
