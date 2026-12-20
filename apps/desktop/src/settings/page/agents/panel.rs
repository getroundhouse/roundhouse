use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{Shaped as _, Typeset as _};

pub(in super::super) fn command(made_with: &str, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .w_full()
        .pl(look::Space::Medium)
        .pr(look::Space::XSmall)
        .py(look::Space::XSmall)
        .gap(look::Space::Small)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
        .typeset_code(window, cx)
        .child(div().text_color(colors.text_faint).child("$"))
        .child(div().flex_1().min_w_0().truncate().child(made_with.to_string()))
        .child(look::copy_button("accounts-copy-command", made_with.to_string(), "Copy command", window, cx))
}
