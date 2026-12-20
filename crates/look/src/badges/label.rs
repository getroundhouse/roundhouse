use gpui_kit::{App, Hsla, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div};

use super::badge::height;
use crate::colors::Tint;
use crate::shape::EDGE;
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

/// `color` is the one whoever made it gave it, such as a GitHub label's.
pub fn label(words: impl Into<SharedString>, color: Hsla, surface: Hsla) -> Label {
    Label { words: words.into(), tint: Tint::on(color, surface) }
}

#[derive(IntoElement)]
#[must_use]
pub struct Label {
    words: SharedString,
    tint: Tint,
}

impl RenderOnce for Label {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(height(window))
            .px(Space::Small)
            // Round, since its colour is someone else's rather than one of the app's.
            .rounded_full()
            .border(EDGE)
            .border_color(self.tint.edge)
            .bg(self.tint.fill)
            .typeset(Type::Detail, window)
            .text_color(self.tint.text)
            .child(self.words)
    }
}
