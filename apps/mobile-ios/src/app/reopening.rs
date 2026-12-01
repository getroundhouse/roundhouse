//! iOS can end an app in the background without a word, so the app opens where it was left.

use gpui_kit::{App, Context, Window};
use protocol::model::{HubKey, WorkspaceId};

use super::MobileApp;
use crate::hub_link::listed;

impl MobileApp {
    pub(super) fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(followed) = self.followed.as_mut().filter(|followed| followed.reopens) else { return };
        let link = followed.link.read(cx);
        let Some(records) = link.ready().map(|hub| hub.feed.snapshot()) else { return };
        followed.reopens = false;
        if self.open.chat.is_some() || self.open.panel.is_some() {
            return;
        }
        let can_show = |id: &WorkspaceId| records.workspace(id).is_some_and(listed);
        let last = self.preferences.last_workspace(Some(&HubKey::from(link.paired().fingerprint.as_str()))).cloned();
        match last.filter(can_show) {
            Some(workspace) => self.open_workspace(&workspace, window, cx),
            None => self.left_on(None, cx),
        }
    }

    pub(super) fn left_on(&mut self, workspace: Option<&WorkspaceId>, cx: &App) {
        if let Some(followed) = &self.followed {
            let hub = HubKey::from(followed.link.read(cx).paired().fingerprint.as_str());
            self.preferences.left_on(Some(&hub), workspace);
        }
    }
}
