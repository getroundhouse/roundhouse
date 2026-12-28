use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::{
    App, ElementId, Hsla, InteractiveElement as _, ParentElement as _, Pixels, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};

use super::{Button, ButtonKind, glyph_button};
use crate::{Colors, ControlSize, Corner, EDGE, IconSize, IconSizing as _, Input, Shaped as _, colors};

const TARGET: &str = "compact-icon-button";
pub(super) const SIZE: ControlSize = ControlSize::Small;
const FACE: Pixels = px(20.0);

/// Cover less of the content underneath the button while keeping a small button’s full target.
pub fn compact_icon_button(id: impl Into<ElementId>, icon: IconName, window: &Window, cx: &App) -> Button {
    with_fill(id, icon, colors(cx).raised, window, cx)
}

/// Fills under the pointer and during a press.
pub(crate) fn fills(c: &Colors) -> (Hsla, Hsla) {
    (c.raised_pressed, c.button)
}

pub(crate) fn with_fill(id: impl Into<ElementId>, icon: IconName, fill: Hsla, window: &Window, cx: &App) -> Button {
    let c = colors(cx);
    let (hover, pressed) = fills(c);
    let size = match Input::of(window) {
        Input::Pointer => IconSize::Regular,
        Input::Touch => IconSize::Small,
    };
    let face = div()
        .id("face")
        .flex_none()
        .size(FACE)
        .flex()
        .items_center()
        .justify_center()
        .corners(Corner::Control)
        .border(EDGE)
        .border_color(c.control_edge)
        .bg(fill)
        .group_hover(TARGET, move |face| face.bg(hover))
        .group_active(TARGET, move |face| face.bg(pressed))
        .child(Icon::new(icon).sized(size, window).text_color(c.text));
    // The focus ring surrounds the whole target. Its corners follow the inset face.
    let inset = (SIZE.height(window) - FACE) / 2.0;
    glyph_button(id, ButtonKind::Borderless, SIZE, face).kit(|button| {
        button.custom(ButtonCustomVariant::new(cx)).group(TARGET).rounded(Corner::Control.radius() + inset)
    })
}
