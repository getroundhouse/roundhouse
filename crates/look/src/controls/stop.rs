use gpui_kit::{App, ElementId, Hsla, IntoElement, RenderOnce, Styled as _, Window};

use super::{Button, ButtonKind, glyph_button};
use crate::{ControlSize, Corner, Shaped as _, colors};

pub fn stop_button(id: impl Into<ElementId>, size: ControlSize, cx: &App) -> Button {
    stop_with(id, size, colors(cx).on_main)
}

pub(crate) fn stop_with(id: impl Into<ElementId>, size: ControlSize, fill: Hsla) -> Button {
    let square = StopSquare { of: size, fill };
    glyph_button(id, ButtonKind::Main, size, square).accessibility_label("Stop")
}

/// As wide as five twelfths of a button of its size, which it finds as it's drawn, as the button does.
#[derive(IntoElement)]
struct StopSquare {
    of: ControlSize,
    fill: Hsla,
}

impl RenderOnce for StopSquare {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        gpui_kit::div().size(self.of.height(window) * (5.0 / 12.0)).corners(Corner::Glyph).bg(self.fill)
    }
}
