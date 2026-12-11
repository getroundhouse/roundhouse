use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement as _, Pixels, RenderOnce, Styled as _, Window, div, px,
};

use super::PillKind;
use crate::colors::colors;
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::typography::Typeset as _;

/// As tall as a small control, so it sits in a line of body text.
pub(crate) const HEIGHT: Pixels = px(24.0);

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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(HEIGHT, window, cx)
    }
}

impl Pill {
    /// Drawn `height` tall, which in the app is [`HEIGHT`]. It's given rather than read here, so that `on_boards` can
    /// draw an option that isn't decided at another height.
    pub(crate) fn drawn(self, height: Pixels, window: &mut Window, cx: &mut App) -> Div {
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
