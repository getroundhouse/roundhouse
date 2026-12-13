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
        daemon.client().repo_add(daemon.repo().to_str().unwrap()).unwrap();
        let mut ui = Self::open(cx, daemon);
        ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
        ui
    }

    pub(crate) fn first_project_id(&self) -> ProjectId {
        self.view().records().projects()[0].id.clone()
    }

    pub(crate) fn worktree(&self, id: &WorkspaceId) -> PathBuf {
        let view = self.view();
        let workspace = view.records().workspace(id).unwrap();
        PathBuf::from(workspace.path.clone().unwrap())
    }
}
