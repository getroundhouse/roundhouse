use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, Styled as _, Window, px};
use look::{Space, Type, Typeset as _};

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
