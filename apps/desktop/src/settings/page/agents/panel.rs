use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::Typeset as _;

use super::super::copyable::copyable;

pub(in super::super) fn command(made_with: &str, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    copyable(cx)
        .w_full()
        .typeset_code(window, cx)
        .child(div().text_color(colors.text_faint).child("$"))
        .child(div().flex_1().min_w_0().truncate().child(made_with.to_string()))
        .child(look::copy_button("accounts-copy-command", made_with.to_string(), "Copy command", window, cx))
}
