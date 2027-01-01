//! What a right-click offers on words in a chat that aren't a link.

use gpui_kit::ClipboardItem;
use gpui_kit::assets::IconName;
use look::{MenuRow, menu_row};

/// For what's selected, which only what holds the selection can copy.
pub fn copy_selected_row() -> MenuRow {
    menu_row("Copy").icon(IconName::Copy).copies()
}

/// `text` is the reply as the agent wrote it.
pub fn copy_reply_row(text: impl Into<String>) -> MenuRow {
    let text = text.into();
    let copy = menu_row("Copy reply").icon(IconName::Copy).copies();
    copy.on_choose(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
}
