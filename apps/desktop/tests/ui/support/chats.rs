#![cfg(test)]

use gpui_kit::{AppContext as _, SharedString};
use protocol::model::ChatId;

use super::Ui;

impl Ui<'_> {
    pub(crate) fn active_chat(&self) -> ChatId {
        let pane = self.pane().unwrap();
        self.cx.read_entity(&pane, |p, _| p.active.clone().unwrap())
    }

    pub(crate) fn open_chats(&self) -> Vec<ChatId> {
        let pane = self.pane().unwrap();
        self.cx.read_entity(&pane, |p, _| {
            p.chats().iter().filter(|s| s.closed_at_ms.is_none()).map(|s| s.id.clone()).collect()
        })
    }

    /// It's the one that wasn't open before, rather than the last, since two chats made within a millisecond needn't be
    /// listed in the order they were made.
    pub(crate) fn new_chat(&mut self) -> ChatId {
        let before = self.open_chats();
        self.pick_item("new-tab", "New chat");
        self.wait("the new chat", |ui| ui.open_chats().len() > before.len());
        let newest = self.open_chats().into_iter().find(|id| !before.contains(id)).unwrap();
        self.wait("the new chat to show", |ui| ui.active_chat() == newest && ui.transcript().is_some());
        self.wait_for_editable_draft();
        newest
    }

    pub(crate) fn show_chat(&mut self, id: &ChatId) {
        self.click(SharedString::from(format!("chat-{id}")));
        self.wait("the chat to show", |ui| ui.active_chat() == *id && ui.transcript().is_some());
    }

    pub(crate) fn show_chat_for_editing(&mut self, id: &ChatId) {
        self.show_chat(id);
        self.wait_for_editable_draft();
    }

    // A cached transcript can appear before the hub sends the current draft.
    pub(crate) fn wait_for_editable_draft(&mut self) {
        self.wait("the draft to be editable", |ui| ui.on("send"));
    }

    /// Makes the chat active from outside the window, as another client's change can, so nothing under the pointer
    /// sees the chat it was over go.
    pub(crate) fn activate_chat(&mut self, id: &ChatId) {
        let pane = self.pane().unwrap();
        self.cx.update_entity(&pane, |p, cx| p.activate(id.clone(), cx));
        self.wait("the chat to show", |ui| ui.active_chat() == *id && ui.transcript().is_some());
    }

    /// Closes a chat with its tab's button, with the pointer over its tab first, since that's when the button shows.
    pub(crate) fn close_from_tab(&mut self, chat: &ChatId) {
        self.hover(SharedString::from(format!("chat-{chat}")));
        self.click(SharedString::from(format!("close-chat-{chat}")));
    }
}
