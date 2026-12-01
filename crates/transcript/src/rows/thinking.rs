//! Opened, the line says only that it's thinking, so the start isn't shown twice.

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, div,
};

use super::line::{self, Line, Part};
use super::tools::Toggle;
use super::written;
use crate::find::Part as Text;
use crate::item_key::ItemKey;

pub(super) const ICON: IconName = IconName::Brain;

pub(super) fn draw(thought: &str, toggle: &Toggle, cx: &App) -> AnyElement {
    let summary = (!toggle.open).then(|| Part::start_of(thought));
    let line = Line::new(ICON, "Thinking").part(summary);
    let opened = || {
        Some(
            text(toggle.key, written(toggle, Text::Thinking, thought, None, crate::texts::Draws::default()), cx)
                .into_any_element(),
        )
    };
    line::drawn(line, None, opened, toggle, cx)
}

/// Wherever it is, it's known by its [`find::view_id`].
pub(super) fn text(key: &ItemKey, text: impl IntoElement, cx: &App) -> impl IntoElement {
    div()
        .id(key.element("thinking"))
        .mb(look::Space::XSmall)
        .text_color(look::colors(cx).text_muted)
        .child(text)
        .test_support()
}
