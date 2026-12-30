use gpui_kit::{Context, Entity, Window};

use super::drawer::{Drawer, Place};
use super::open::OpenChat;
use super::{MobileApp, Open};
use crate::chat::{ChatView, ChatViewEvent};

impl MobileApp {
    pub(super) fn open_chat(&mut self, chat: Entity<ChatView>, window: &mut Window, cx: &mut Context<Self>) {
        let events = cx.subscribe_in(&chat, window, |app, _, event: &ChatViewEvent, window, cx| match event {
            ChatViewEvent::RetryWorkspace => app.connect_again(cx),
            ChatViewEvent::Back => app.settle(Place::Drawer, window, cx),
            ChatViewEvent::GoTo(client_ui::Destination::Project(id)) => {
                app.open = Open::project(id.clone());
                app.left_on(None);
                cx.notify();
            }
            ChatViewEvent::GoTo(client_ui::Destination::Workspace(workspace)) => {
                app.open_workspace(workspace, None, window, cx);
            }
            ChatViewEvent::GoTo(client_ui::Destination::Chat(workspace, chat)) => {
                app.open_workspace(workspace, Some((chat, None)), window, cx);
            }
            ChatViewEvent::GoTo(client_ui::Destination::Proposal(workspace, chat, proposal)) => {
                app.open_workspace(workspace, Some((chat, Some(proposal))), window, cx);
            }
        });
        let id = chat.read(cx).workspace();
        self.left_on(Some(id));
        if let Some(followed) = self.followed_mut() {
            followed.recent.retain(|other| other != id);
            followed.recent.insert(0, id.clone());
            // Recent leaves out the open workspace.
            followed.recent.truncate(super::search::RECENT + 1);
        }
        let drawer = Drawer::opening(&self.open, window, cx);
        self.cancel_search(window, cx);
        self.open.panel = None;
        self.open.pan = None;
        self.open.chat = Some(OpenChat { chat, drawer, _events: events });
        self.error = None;
        cx.notify();
    }
}
