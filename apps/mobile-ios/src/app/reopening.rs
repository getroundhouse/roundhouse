//! iOS can end an app in the background without a word, so the app opens where it was left.

use gpui_kit::{Context, Window};
use protocol::model::WorkspaceId;

use super::MobileApp;
use crate::hub_link::listed;

impl MobileApp {
    pub(super) fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let occupied = self.open.chat.is_some() || self.open.panel.is_some();
        let Some(followed) = self.followed_mut().filter(|followed| followed.reopens) else { return };
        let link = followed.link.read(cx);
        let Some(records) = link.ready().map(|hub| hub.feed.snapshot()) else { return };
        if occupied {
            followed.reopens = false;
            return;
        }
        if !records.workspaces_loaded() {
            return;
        }
        followed.reopens = false;
        let can_show = |id: &WorkspaceId| records.workspace(id).is_some_and(listed);
        let last = self.preferences.last_workspace(Some(&link.paired().hub_key)).cloned();
        match last.filter(can_show) {
            Some(workspace) => self.open_workspace(&workspace, None, window, cx),
            None => self.left_on(None),
        }
    }

    pub(super) fn left_on(&mut self, workspace: Option<&WorkspaceId>) {
        if let Some(hub) = self.hubs.shown() {
            self.preferences.left_on(Some(&hub.hub_key), workspace);
        }
    }
}
