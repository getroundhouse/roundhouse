use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{App, ElementId, SharedString, Styled as _, Window};

use super::{Button, ButtonKind, button};
use crate::{ControlSize, IconSizing as _, colors};

/// The words and the trailing icon are one target when a pending step needs attention.
pub fn pending_action(
    id: impl Into<ElementId>,
    size: ControlSize,
    words: impl Into<SharedString>,
    icon: IconName,
    window: &Window,
    cx: &App,
) -> Button {
    button(id, ButtonKind::Borderless, size, words)
        .after(Icon::new(icon).sized(size.icon_with_words(), window))
        .kit(|action| action.text_color(colors(cx).current))
}
