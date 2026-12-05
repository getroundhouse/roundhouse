use gpui_kit::base::input::{InputEditorStyle, TabSize};
use gpui_kit::{App, Edges, px};

/// A tab's width, in spaces, as the file tab has drawn one.
pub(crate) const TAB: TabSize = TabSize { tab_size: 4, hard_tabs: true };

/// The editor in `look`'s colours. A line's own colours come from its highlighter, and its number's from
/// [`crate::numbers::Numbers`].
pub(crate) fn editor_style(cx: &App) -> InputEditorStyle {
    let colors = look::colors(cx);
    InputEditorStyle {
        foreground: colors.text,
        muted_foreground: colors.text_faint,
        background: colors.pane,
        selection: colors.selection(),
        caret: colors.text,
        // As the chat marks what's found.
        search_match: Some(colors.found()),
        search_match_current: Some(colors.found_here()),
        ..InputEditorStyle::default()
    }
}

/// Room above the first line and below the last.
pub(crate) fn paddings() -> Edges<gpui_kit::Pixels> {
    let room = look::Space::XSmall.size();
    Edges { top: room, bottom: room, left: px(0.), right: px(0.) }
}
