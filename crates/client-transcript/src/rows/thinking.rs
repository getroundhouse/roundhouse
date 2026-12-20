//! Opened, the line says only that it's thinking, so the start isn't shown twice.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, Window, div,
};

use super::line::{self, CallLine, call_line};
use super::tools::Toggle;
use super::written;
use crate::find::Part as Text;
use crate::item_key::ItemKey;

pub(super) const ICON: IconName = IconName::Brain;

pub(super) fn draw(thought: &str, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let line = call_line(toggle.line_id(), ICON, "Thinking")
        .when_some(line::start_while_closed(thought, toggle.open), CallLine::summary);
    let opened = || {
        Some(
            text(toggle.key, written(toggle, Text::Thinking, thought, None, crate::texts::Draws::default()), cx)
                .into_any_element(),
        )
    };
    line::drawn(line, None, opened, toggle, window, cx)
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
