use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};

use super::PillKind;
use crate::colors::colors;
use crate::control_sizes::ControlSize;
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::typography::Typeset as _;

/// `value` is its words, or its words with what's marked in them, such as what a find matched.
pub fn pill(kind: PillKind, value: impl IntoElement) -> Pill {
    Pill { kind, value: value.into_any_element() }
}

#[derive(IntoElement)]
#[must_use]
pub struct Pill {
    kind: PillKind,
    value: AnyElement,
}

impl RenderOnce for Pill {
    /// As tall as a small control, as a regular chip is, so it sits in a line of body text beside one.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = ControlSize::Small.height(window);
        let (words, fill) = self.kind.colors(colors(cx));
        div()
            .flex()
            .items_center()
            .min_w_0()
            .h(height)
            .px(Space::Small)
            .corners(Corner::Control)
            .bg(fill)
            .typeset_code(window, cx)
            .text_color(words)
            .child(div().min_w_0().truncate().child(self.value))
    }
}
