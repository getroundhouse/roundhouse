use client_core::workspace_order::Sort;
use gpui_kit::{Context, Window};
use protocol::model::ProjectId;

use super::{AppView, Linking};
use crate::home::{ArchiveFilter, Home};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Main {
    #[default]
    Workspace,
    /// Home shows, with the selected workspace still selected under it.
    Home,
}

impl AppView {
    pub(crate) fn home_showing(&self) -> bool {
        self.main == Main::Home
    }

    /// Whether Home is drawn, which it isn't while there's no hub, unless the workspace stays drawn while the app
    /// connects to one again, or while this machine's hub is stopped. Otherwise what there is to say about the hub
    /// shows in its place.
    pub(super) fn home_drawn(&self) -> bool {
        let hub = match self.linking() {
            Linking::Ready => true,
            Linking::Connecting | Linking::Stopped(_) => self.pane_to_draw().is_some(),
            Linking::Failed(_) | Linking::AcrossABreak(_) => false,
        };
        self.home_showing() && !self.settings_open() && hub
    }

    /// Opens Home with its search focused, since the composer under it is hidden. It shows what it did when it was last
    /// open.
    pub(crate) fn open_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::sides::dismiss(cx);
        self.main = Main::Home;
        self.home.search.update(cx, |search, cx| search.focus(window, cx));
        // The chat showing is hidden, so a reply that comes now isn't read.
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    /// Showing the selected workspace also gives it the keys and reads it.
    pub(super) fn close_home(&mut self) {
        self.main = Main::Workspace;
    }

    pub(crate) fn home_project(&self) -> Option<&ProjectId> {
        self.home.project.as_ref().filter(|id| self.project(id).is_some())
    }

    pub(crate) fn filter_home(&mut self, project: Option<ProjectId>, cx: &mut Context<Self>) {
        self.change_home(cx, |home| home.project = project);
    }

    pub(crate) fn filter_archived_in_home(&mut self, archived: ArchiveFilter, cx: &mut Context<Self>) {
        self.change_home(cx, |home| home.archived = archived);
    }

    pub(crate) fn sort_home(&mut self, sort: Sort, cx: &mut Context<Self>) {
        self.change_home(cx, |home| home.sort = sort);
    }

    fn change_home(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Home)) {
        change(&mut self.home);
        cx.notify();
    }
}
