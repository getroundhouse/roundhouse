//! Finding what the window drew by the label it gives assistive apps, rather than by element ID, or by the start of
//! its ID, for what a test can't know the ID of, such as a tool call's line.

use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, AppContext as _, ElementId, SharedString, Window};
#[cfg(target_os = "macos")]
use look::Region;

use super::Ui;
use super::click::{click_at, pressable};

/// The ID the kit gives the menu that's open.
pub(crate) const MENU: &str = "popup-menu";

/// The first element with this label that shows inside `region`, in the order the window lists them, for a label
/// several have, such as two tool calls that did the same thing, rather than anything outside it with the same label,
/// such as the sidebar's `Search` beside a search's line in the chat. One scrolled out of sight is skipped, since it
/// can't be pointed at. For the gallery, which only a Mac draws.
#[cfg(target_os = "macos")]
pub(crate) fn first_labelled_in(window: &Window, region: Region, label: &str) -> Option<ElementSnapshot> {
    let region = ElementId::Name(region.id().into());
    window.find_all_by_label(label).into_iter().find(|found| found.visible() && found.path().contains(&region))
}

/// The ID of the one element labelled `label`, to act on it.
pub(crate) fn labelled(window: &Window, label: &str) -> ElementId {
    window.find_by_label(label).path().last().unwrap().clone()
}

/// Clicks the item labelled `label` in the menus that are open, rather than anything else with that label, such as the
/// pull request's button of the same name, where it's drawn, as [`open_menu_item`] finds it. Like
/// [`click`](super::click), it draws a frame to find it and none after, for a test that counts the frames that follow,
/// and refuses an item that's off.
pub(crate) fn click_menu_item(window: &mut Window, label: &str, cx: &mut App) {
    window.render_frame(cx);
    let item = open_menu_item(window, label);
    pressable(&item, label);
    click_at(window, item.bounds().center(), cx);
}

/// The one item labelled `label` in the menus that are open, even if something outside them has the same label, such
/// as the button a picker's menu opened from. An item's ID is its place in its menu, which a submenu has again, so it's
/// found by its label.
pub(crate) fn open_menu_item(window: &Window, label: &str) -> ElementSnapshot {
    let menu = ElementId::Name(MENU.into());
    let mut items = window.find_all_by_label(label).into_iter().filter(|found| found.path().contains(&menu));
    let item = items.next().unwrap_or_else(|| panic!("the open menu has nothing labelled {label}"));
    assert!(items.next().is_none(), "the open menu has more than one item labelled {label}");
    item
}

/// The ID of the one item labelled `label` in the menu that's open, as [`open_menu_item`] finds it. For the gallery,
/// which only a Mac draws.
#[cfg(target_os = "macos")]
pub(crate) fn menu_item(window: &Window, label: &str) -> ElementId {
    open_menu_item(window, label).path().last().unwrap().clone()
}

impl Ui<'_> {
    /// Opens the menu of the picker with ID `picker`, and clicks its item labelled `label`.
    pub(crate) fn pick_item(&mut self, picker: &str, label: &str) {
        self.click(SharedString::from(picker.to_string()));
        self.click_menu_item(label);
    }

    /// Clicks the one element labelled `label`, such as a menu item.
    pub(crate) fn click_label(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| labelled(window, label)).unwrap();
        self.click(id);
    }

    /// Clicks the item labelled `label` in the menus that are open, with [`click_menu_item`], and draws what it changed.
    pub(crate) fn click_menu_item(&mut self, label: &str) {
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| click_menu_item(window, label, cx)).unwrap();
        self.frame();
    }

    /// Whether the last frame labelled the element with ID `id`, or something inside it, `label`.
    pub(crate) fn shows_label(&mut self, id: &str, label: &str) -> bool {
        let element = ElementId::Name(id.to_string().into());
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                window.find_all_by_label(label).iter().any(|found| found.path().contains(&element))
            })
            .unwrap()
    }

    /// The labels the last frame gave the element with ID `id` and what's inside it, in the order the window lists
    /// them, for a failure to say what [`Ui::shows_label`] found instead.
    pub(crate) fn labels_in(&mut self, id: &str) -> Vec<String> {
        let element = ElementId::Name(id.to_string().into());
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                let inside = window.elements().into_iter().filter(|found| found.path().contains(&element));
                inside.filter_map(|found| found.label().map(str::to_owned)).collect()
            })
            .unwrap()
    }

    /// Each element drawn with this label, in the order it was drawn.
    pub(crate) fn labelled(&mut self, label: &str) -> Vec<ElementSnapshot> {
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.find_all_by_label(label)).unwrap()
    }

    /// Clicks the element at `position` among those with this label, as [`Ui::labelled`] finds them.
    pub(crate) fn click_labelled(&mut self, label: &str, position: usize) {
        let found = self.labelled(label);
        let element = found.get(position).unwrap_or_else(|| panic!("no element {position} labelled {label}"));
        self.click(element.path().last().unwrap().clone());
    }

    /// Each element drawn whose ID starts with `part`. The transcript gives each item's parts an ID of the part's
    /// name and then the item's identity, such as `output/` and then the call's.
    pub(crate) fn shown(&mut self, part: &str) -> Vec<ElementId> {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                let ids = window.elements().into_iter().filter_map(|e| e.path().last().cloned());
                ids.filter(|id| matches!(id, ElementId::Name(name) if name.starts_with(part))).collect()
            })
            .unwrap()
    }
}
