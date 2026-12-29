use client_ui::chat_column;
pub use client_ui::chat_column::COMPOSER_WIDTH;
use gpui_kit::{Div, IntoElement, ParentElement as _, Pixels, Styled as _, div};

use crate::transcript::Model;

pub const ABOVE_THE_COMPOSER: look::Space = look::Space::XSmall;

/// Nothing in a subagent's tab, which has no composer.
pub(crate) fn room_under(m: &Model) -> Pixels {
    if m.alone.is_some() { Pixels::ZERO } else { ABOVE_THE_COMPOSER.size() }
}

/// Such as a note, so it starts where the rows do in a pane of any width.
pub fn in_column(content: impl IntoElement) -> Div {
    div().w_full().px(chat_column::OUTLINE).child(column(content))
}

/// Centres `content` on the chat's column, reaching a little past it on each side, for the composer and the list's
/// button back to its latest row. In a pane too narrow for both, it keeps its own margin from the pane's edges, so it
/// reaches less far past the column.
pub fn around_column(content: impl IntoElement) -> Div {
    div()
        .w_full()
        .px(look::Space::Large)
        .flex()
        .justify_center()
        .child(div().w_full().max_w(COMPOSER_WIDTH).child(content))
}

pub(super) fn column(content: impl IntoElement) -> Div {
    div()
        .w_full()
        .px(chat_column::MARGIN)
        .flex()
        .justify_center()
        .child(div().w_full().max_w(chat_column::WIDTH).child(content))
}
