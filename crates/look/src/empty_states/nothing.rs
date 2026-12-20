use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};

use crate::colors::colors;
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

pub(super) const ROOM: Space = Space::XLarge;

pub fn nothing_to_show(words: impl Into<SharedString>) -> NothingToShow {
    NothingToShow { words: words.into(), id: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct NothingToShow {
    words: SharedString,
    id: Option<ElementId>,
}

impl NothingToShow {
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl RenderOnce for NothingToShow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // It grows to fill a column it's in, and fills anything else, so its line is in the middle of the room.
        let drawn = div()
            .flex_1()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(ROOM)
            .text_center()
            .typeset(Type::Body, window)
            .text_color(colors(cx).text_muted)
            .child(self.words.clone());
        // The kit doesn't expose plain text to assistive apps.
        match self.id {
            Some(id) => drawn.id(id).role(Role::Status).aria_label(self.words).test_support().into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}
