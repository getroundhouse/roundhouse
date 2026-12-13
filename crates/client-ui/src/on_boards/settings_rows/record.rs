use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Styled as _, Window, div, px};
use look::{ButtonKind, ControlSize, Lined as _, Space, Type, Typeset as _};

pub(super) fn pane(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    v_flex()
        .w(px(784.0))
        .p(Space::XXLarge)
        .bg(colors.pane)
        .text_color(colors.text)
        .typeset(Type::Body, window)
        .gap(Space::XLarge)
}

pub(super) fn record(cx: &App) -> Div {
    h_flex().w_full().gap(Space::Large).line_under(cx)
}

pub(super) fn headings(window: &Window, cx: &App) -> Div {
    record(cx).py(Space::Small).typeset(Type::Detail, window).text_color(look::colors(cx).text_muted)
}

pub(super) fn name() -> Div {
    div().flex_1().min_w_0().truncate()
}

pub(super) fn column(width: f32) -> Div {
    div().flex_none().w(px(width))
}

pub(super) fn actions() -> Div {
    h_flex().flex_none().justify_end().w(px(28.0))
}

pub(super) fn more(id: &'static str, label: &'static str) -> look::Button {
    look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, Lucide::Ellipsis).accessibility_label(label)
}
