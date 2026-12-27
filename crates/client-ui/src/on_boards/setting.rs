use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use look::{Lined as _, Space, Type, Typeset as _};

/// As the app's Settings draws a row, with what belongs under it across the row's whole width.
pub(super) fn setting(
    label: &'static str,
    note: &'static str,
    control: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let text = v_flex().flex_1().min_w_0().gap(Space::XSmall).child(div().emphasis().child(label)).child(
        div().text_color(look::colors(cx).text_muted).child(note).max_w(px(600.0)).typeset(Type::Detail, window),
    );
    v_flex()
        .w_full()
        .gap(Space::Medium)
        .py(Space::Large)
        .line_under(cx)
        .child(h_flex().gap(Space::Large).child(text).child(div().flex_none().child(control)))
}
