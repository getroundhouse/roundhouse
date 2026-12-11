use gpui_kit::{App, Hsla, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, hsla};

use super::badge::height;
use crate::colors::Strength;
use crate::shape::EDGE;
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

/// `color` is the one whoever made it gave it, such as a GitHub label's.
pub fn label(words: impl Into<SharedString>, color: Hsla) -> Label {
    Label { words: words.into(), color }
}

#[derive(IntoElement)]
#[must_use]
pub struct Label {
    words: SharedString,
    color: Hsla,
}

impl RenderOnce for Label {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let words = readable(self.color);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(height(window))
            .px(Space::Small)
            // Round, since its colour is someone else's rather than one of the app's.
            .rounded_full()
            .border(EDGE)
            .border_color(Strength::Strong.of(words))
            .bg(Strength::Soft.of(words))
            .typeset(Type::Detail, window)
            .text_color(words)
            .child(self.words)
    }
}

/// Gives `color` the lightness a label's words have on the pane whatever the colour, so a pale yellow and a dark red
/// read alike. Its saturation is held where a very saturated hue would glare.
pub(super) fn readable(color: Hsla) -> Hsla {
    hsla(color.h, color.s.min(0.75), color.l.clamp(0.72, 0.82), 1.0)
}
