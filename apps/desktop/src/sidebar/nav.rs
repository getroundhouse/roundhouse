use client_ui::sidebar::ROW_SIZE;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, IconNamed, h_flex, v_flex};
use gpui_kit::{Context, Div, IntoElement, ParentElement, Styled, Window};
use look::Lined as _;

use super::{LIST_PAD, row_icon};
use crate::app::{AppView, TOP_STRIP};

/// The switcher starts at the same inset in the workspace list and Settings.
pub(crate) fn navigation(window: &Window) -> Div {
    v_flex().flex_none().pt(TOP_STRIP.height(window) + LIST_PAD.size()).px(LIST_PAD)
}

/// The hub, Home, Create and Search, with as much room around them as around the list, so their icons line up.
pub(super) fn nav(app: &AppView, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    // The dialog opens while another workspace is being made, and its Create waits.
    let can_create = app.current_project().is_some();
    navigation(window)
        .w_full()
        .pb(LIST_PAD)
        .gap(look::Space::XSmall)
        .line_under(cx)
        .child(super::hub::render(app, window, cx))
        .child(
            item("home", Lucide::House, "Home", window, cx)
                .chosen(app.home_showing())
                .on_click(cx.listener(|t, _, window, cx| t.open_home(window, cx))),
        )
        .child(
            item("create", IconName::Plus, "Create", window, cx)
                .off(!can_create)
                .tooltip_with_action("New workspace", &crate::NewWorkspace)
                .on_click(cx.listener(|t, _, window, cx| t.new_workspace_here(window, cx))),
        )
        .child(
            item("search", IconName::Search, "Search", window, cx)
                .off(!app.is_connected())
                .tooltip_with_action("Search transcripts", &crate::SearchTranscripts)
                .on_click(cx.listener(|t, _, window, cx| t.open_palette(true, window, cx))),
        )
}

/// An item: a muted icon and label, chosen while what it opens is showing.
fn item(
    id: &'static str,
    icon: impl IconNamed,
    label: &'static str,
    window: &Window,
    cx: &mut Context<AppView>,
) -> look::ListRow {
    let muted = look::colors(cx).text_muted;
    let content =
        h_flex().w_full().gap(look::Space::Small).text_color(muted).child(row_icon(icon, muted, window)).child(label);
    look::list_row(id, ROW_SIZE).button(label).child(content)
}
