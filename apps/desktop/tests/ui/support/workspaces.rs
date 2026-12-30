use std::path::PathBuf;

use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{ProjectId, WorkspaceId};

use super::{TestDaemon, Ui};

pub(crate) fn sidebar_row(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("workspace-{id}")))
}

pub(crate) fn home_row(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("home-{id}")))
}

/// The workspace's pencil, which shows while something typed in it isn't sent.
pub(crate) fn pencil(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("draft-{id}")))
}

impl<'a> Ui<'a> {
    pub(crate) fn open_with_a_repository(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> Self {
        test_hub::add_checkout(&daemon.client(), &daemon.repo());
        let mut ui = Self::open(cx, daemon);
        ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
        ui
    }

    pub(crate) fn wait_for_editable_sidebar(&mut self) {
        self.wait("the sidebar to allow edits", |ui| ui.view().sidebar_editable());
    }

    pub(crate) fn pin_workspace(&mut self, id: &WorkspaceId) {
        self.wait_for_editable_sidebar();
        self.right_click(sidebar_row(id));
        self.click_menu_item("Pin workspace");
    }

    pub(crate) fn start_adding_section(&mut self) {
        self.wait_for_editable_sidebar();
        self.pick_item("sidebar-add", "Add section");
    }

    pub(crate) fn first_project_id(&self) -> ProjectId {
        self.view().records().projects()[0].id.clone()
    }

    pub(crate) fn worktree(&mut self, id: &WorkspaceId) -> PathBuf {
        let path = |ui: &Ui| ui.view().records().workspace_detail(id).and_then(|detail| detail.path.clone());
        self.wait("the worktree path", |ui| path(ui).is_some());
        PathBuf::from(path(self).unwrap())
    }
}
