use gpui_kit::component::v_flex;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, TestSupportExt as _,
    Window, div,
};
use look::{Lined as _, Typeset as _};

pub(super) fn list(cx: &App) -> Div {
    v_flex().line_over(cx)
}

pub(super) fn said_in_the_list(
    id: &'static str,
    said: SharedString,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    div()
        .id(id)
        .py(look::Space::Large)
        .line_under(cx)
        .typeset(look::Type::Body, window)
        .text_color(colors.text_muted)
        .child(said)
        .test_support()
}
