use client_core::workspace_order::Sort;
use gpui_kit::{Context, Window};
use protocol::model::ProjectId;

use super::AppView;
use crate::home::{ArchiveFilter, Home};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Main {
    #[default]
    Workspace,
    /// Home shows, with the selected workspace still selected under it.
    Home,
    NewWorkspace {
        from_home: bool,
    },
    Starting,
}

impl AppView {
    pub(crate) fn home_showing(&self) -> bool {
        self.main == Main::Home
    }

    pub(crate) fn workspace_showing(&self) -> bool {
        self.main == Main::Workspace
    }

    pub(crate) fn draft_showing(&self) -> bool {
        matches!(self.main, Main::NewWorkspace { .. })
    }

    pub(crate) fn starting_workspace(&self) -> bool {
        self.main == Main::Starting
    }

    /// Keep Home open through retries, including when there's no selected workspace.
    pub(super) fn home_drawn(&self) -> bool {
        self.home_showing() && !self.settings_open() && self.linking.keeps_page()
    }

    /// Opens Home with its search focused, since the composer under it is hidden. It shows what it did when it was last
    /// open.
    pub(crate) fn open_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::sides::dismiss(cx);
        self.leave_start(cx);
        self.main = Main::Home;
        self.home.search.update(cx, |search, cx| search.focus(window, cx));
        // The chat showing is hidden, so a reply that comes now isn't read.
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    /// Showing the selected workspace also gives it the keys and reads it.
    pub(super) fn show_workspace(&mut self, cx: &mut Context<Self>) {
        self.leave_start(cx);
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
