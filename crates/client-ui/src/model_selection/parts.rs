use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ControlSize, Corner, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Strength, Type, Typeset as _};

pub(super) fn heading(window: &Window) -> Div {
    h_flex().h(RowSize::Small.height(window)).flex_none().px(Space::Small).gap(Space::Small)
}

pub(super) fn detail(text: impl Into<gpui_kit::SharedString>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.into())
}

pub(super) fn grow() -> Div {
    div().flex_1().min_w_0()
}

pub(super) fn number(value: usize, active: bool, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    h_flex()
        .flex_none()
        .justify_center()
        .size(ControlSize::Small.height(window))
        .corners(Corner::Control)
        .bg(if active { c.brand } else { Strength::XSoft.of(c.text) })
        .text_color(if active { c.on_main } else { c.text_muted })
        .typeset(Type::Detail, window)
        .emphasis()
        .child(value.to_string())
}

pub(super) fn check(window: &Window, cx: &App) -> Icon {
    Icon::new(Glyph::Check).sized(IconSize::Regular, window).text_color(look::colors(cx).current)
}
