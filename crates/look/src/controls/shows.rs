use gpui_kit::component::button::Button as KitButton;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{SharedString, Window};

use super::sizing::Shape;
use crate::dimensions::Width;

/// What a button shows, given to the kit as it's drawn, since only then is it known whether there's room for its words.
#[derive(Default)]
pub(super) struct Shows {
    pub(super) words: Option<SharedString>,
    pub(super) icon: bool,
    /// What an assistive app calls it, where its words don't say.
    pub(super) label: Option<SharedString>,
    pub(super) only_its_icon_when_compact: bool,
}

impl Shows {
    /// Gives `kit` its words, or only its icon in a compact layout where it's asked to, called by its words. Returns
    /// the shape it's drawn in, which is a square without its words.
    pub(super) fn given(self, kit: KitButton, shape: Shape, window: &Window) -> (KitButton, Shape) {
        let only_icon = self.only_its_icon_when_compact && self.icon && Width::of(window) == Width::Compact;
        let (kit, label, shape) = match self.words {
            Some(words) if only_icon => (kit, self.label.or(Some(words)), shape.square()),
            Some(words) => (kit.label(words), self.label, shape),
            None => (kit, self.label, shape),
        };
        (kit.when_some(label, KitButton::accessibility_label), shape)
    }
}
