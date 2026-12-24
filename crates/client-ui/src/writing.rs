//! A writing field inside a larger task. Prompts and comments have a single surface for words and actions.

use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, Styled as _};
use look::{Corner, EDGE, Shaped as _, Strength};

pub(crate) const CORNER: Corner = Corner::Control;

pub(crate) fn frame(focused: bool, cx: &App) -> Div {
    let line = if focused { look::surfaces(cx).field_focus } else { look::colors(cx).control_edge };
    v_flex().w_full().relative().corners(CORNER).border(EDGE).border_color(line)
}

pub(crate) fn field(focused: bool, cx: &App) -> Div {
    frame(focused, cx).bg(Strength::Strong.of(look::colors(cx).control_edge))
}
