use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{Shaped as _, Typeset as _};

/// Holds something to copy, with its copy button at the end.
pub(super) fn copyable(cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .pl(look::Space::Medium)
        .pr(look::Space::XSmall)
        .py(look::Space::XSmall)
        .gap(look::Space::Small)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
}

/// The whole of `value`, which wraps where there's no room for it on one line, with its copy button.
pub(super) fn with_copy(
    id: &'static str,
    value: impl Into<SharedString>,
    copies: &'static str,
    window: &Window,
    cx: &App,
) -> Div {
    let value = value.into();
    let copy = look::copy_button(id, value.clone(), copies, window, cx);
    h_flex().gap(look::Space::Small).child(div().min_w_0().typeset_code(window, cx).child(value)).child(copy)
}
