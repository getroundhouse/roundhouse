//! Finds what's drawn by its label, for what a test can't know the ID of, such as a tool call's line.
use desktop_scenes::support::{MENU, open_menu_item};
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, AppContext as _, ElementId, SharedString, Window};

use super::Ui;
use super::click::{click_at, pressable};

pub(crate) fn labelled(window: &Window, label: &str) -> ElementId {
    window.find_by_label(label).path().last().unwrap().clone()
}

fn click_menu_item_drawn(window: &mut Window, label: &str, cx: &mut App) {
    let item = open_menu_item(window, label);
    pressable(&item, label);
    click_at(window, item.bounds().center(), cx);
}

impl Ui<'_> {
    pub(crate) fn tab_to(&mut self, id: &ElementId) {
        self.bring_to_front();
        for _ in 0..80 {
            self.press("tab");
            if self
                .cx
                .update_window(self.handle, |_, window, _| window.try_find(id.clone()).and_then(|e| e.focused()))
                .unwrap()
                == Some(true)
            {
                return;
            }
        }
        panic!("{id:?} was never reached by Tab");
    }

    pub(crate) fn choose_model(&mut self, picker: &'static str, search: &str) {
        self.click(picker);
        self.input(search);
        self.wait(search, |ui| ui.has("apply-model"));
        self.press("enter");
        self.wait("the model picker to close", |ui| !ui.has("agent-picker-panel"));
    }

    pub(crate) fn pick_item(&mut self, picker: &str, label: &str) {
        self.click(SharedString::from(picker.to_string()));
        self.click_menu_item(label);
    }

    pub(crate) fn click_label(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| labelled(window, label)).unwrap();
        self.click(id);
    }

    pub(crate) fn click_menu_item(&mut self, label: &str) {
        // A workspace menu reads its chats before it offers any actions.
        self.wait(label, |ui| ui.shows_label(MENU, label));
        self.cx.update_window(self.handle, |_, window, cx| click_menu_item_drawn(window, label, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn shows_label(&mut self, id: &str, label: &str) -> bool {
        let element = ElementId::Name(id.to_string().into());
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                window.find_all_by_label(label).iter().any(|found| found.path().contains(&element))
            })
            .unwrap()
    }

    /// The labels drawn in `id`, for a failure to say what [`Ui::shows_label`] found instead.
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

    pub(crate) fn labelled(&mut self, label: &str) -> Vec<ElementSnapshot> {
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.find_all_by_label(label)).unwrap()
    }

    pub(crate) fn click_labelled(&mut self, label: &str, position: usize) {
        let found = self.labelled(label);
        let element = found.get(position).unwrap_or_else(|| panic!("no element {position} labelled {label}"));
        self.click(element.path().last().unwrap().clone());
    }

    /// The transcript gives each item's parts an ID of the part's name and then the item's identity, such as `output/`
    /// and then the call's.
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
