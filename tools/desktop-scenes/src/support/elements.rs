use desktop::sidebar_tabs::SidebarTab;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _};
use gpui_kit::{App, ElementId, Window};
#[cfg(target_os = "macos")]
use look::Region;

/// The kit's ID for a popup menu.
pub const MENU: &str = "popup-menu";

/// The first thing labelled `label` in `region`, rather than anything outside it with the same label. One scrolled out
/// of sight is skipped, since it can't be pointed at. For the gallery, which only a Mac draws.
#[cfg(target_os = "macos")]
pub(crate) fn first_labelled_in(window: &Window, region: Region, label: &str) -> Option<ElementSnapshot> {
    let region = ElementId::Name(region.id().into());
    window.find_all_by_label(label).into_iter().find(|found| found.visible() && found.path().contains(&region))
}

/// An item's ID is its place in its menu, which a submenu has again, so it's found by its label.
pub fn open_menu_item(window: &Window, label: &str) -> ElementSnapshot {
    let menu = ElementId::Name(MENU.into());
    let mut items = window.find_all_by_label(label).into_iter().filter(|found| found.path().contains(&menu));
    let item = items.next().unwrap_or_else(|| panic!("the open menu has nothing labelled {label}"));
    assert!(items.next().is_none(), "the open menu has more than one item labelled {label}");
    item
}

/// The ID of the item labelled `label` in the menu that's open, for the gallery, which only a Mac draws.
#[cfg(target_os = "macos")]
#[expect(clippy::unwrap_used, reason = "a broken fixture must fail the test")]
pub(crate) fn menu_item(window: &Window, label: &str) -> ElementId {
    open_menu_item(window, label).path().last().unwrap().clone()
}

pub fn chip(path: &str) -> ElementId {
    ElementId::NamedInteger(format!("file-link/{path}").into(), 0)
}

/// The changes, or all the files where there are none.
pub fn sidebar_loaded(pane: &WorkspacePane, cx: &App) -> bool {
    pane.diff.as_ref().is_some_and(|diff| match pane.sidebar_tab() {
        Some(SidebarTab::Changes) => true,
        Some(SidebarTab::AllFiles) => diff.all_files.read(cx).is_listed(),
        None => false,
    })
}
