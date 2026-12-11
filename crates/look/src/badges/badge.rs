use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};

use super::BadgeKind;
use crate::colors::colors;
use crate::shape::{Corner, Shaped as _};
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

/// Smaller than a pill or a chip, so it reads as said of what it's beside.
pub(crate) const HEIGHT: Pixels = px(18.0);

pub fn badge(kind: BadgeKind, words: impl Into<SharedString>) -> Badge {
    Badge { kind, words: words.into(), id: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct Badge {
    kind: BadgeKind,
    words: SharedString,
    id: Option<ElementId>,
}

impl Badge {
    /// Its ID, which a test finds it by, and which tells assistive apps what it says.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(HEIGHT, window, cx)
    }
}

impl Badge {
    /// Drawn `height` tall, which in the app is [`HEIGHT`]. It's given rather than read here, so that `on_boards` can
    /// draw an option that isn't decided at another height.
    pub(crate) fn drawn(self, height: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
        let (words, fill) = self.kind.colors(colors(cx));
        let drawn = div()
            .flex()
            .flex_none()
            .items_center()
            .h(height)
            .px(Space::Small)
            .corners(Corner::Control)
            .bg(fill)
            .typeset(Type::Detail, window)
            .emphasis()
            .text_color(words)
            .child(self.words.clone());
        match self.id {
            Some(id) => drawn.id(id).aria_label(self.words).test_support().into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}
