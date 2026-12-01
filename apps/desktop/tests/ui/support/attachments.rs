#![cfg(test)]

use gpui_kit::{AppContext as _, ClipboardEntry, ClipboardItem, ExternalPaths};

use super::Ui;

impl Ui<'_> {
    /// Puts `item` on the clipboard and presses the platform's paste key.
    pub(crate) fn paste(&mut self, item: ClipboardItem) {
        self.cx.write_to_clipboard(item);
        self.press("secondary-v");
    }

    /// Typed, with [`Ui::input`], it would go a key at a time, and the kit draws the window again after each.
    pub(crate) fn paste_text(&mut self, text: &str) {
        self.paste(ClipboardItem::new_string(text.to_string()));
    }

    pub(crate) fn attach_a_file(&mut self, name: &str, text: &str) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        let before = self.attached().len();
        self.paste(ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(vec![path].into()))));
        self.wait("the file to be attached", |ui| ui.attached().len() > before);
    }

    /// The button shows only under the pointer, over a tile the tests can't find.
    pub(crate) fn remove_attached(&mut self, id: &protocol::model::AttachmentId) {
        let pane = self.pane().unwrap();
        self.cx.update_entity(&pane, |p, cx| p.click_remove(id, cx));
        self.frame();
    }

    /// The names of what's attached, in order.
    pub(crate) fn attached(&self) -> Vec<String> {
        let pane = self.pane().unwrap();
        self.cx.read_entity(&pane, |p, _| p.attached_names())
    }
}
