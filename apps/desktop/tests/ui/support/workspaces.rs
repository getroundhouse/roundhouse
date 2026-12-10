use std::path::PathBuf;

use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{RepoId, Seq, WorkspaceId};

use super::{Stack, Ui};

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
    pub(crate) fn open_with_a_repository(cx: &'a mut TestAppContext, stack: &Stack) -> Self {
        stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
        let mut ui = Self::open(cx, stack);
        ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
        ui
    }

    /// Closes the window and opens it again, with nothing the first kept in memory.
    pub(crate) fn open_again(&mut self, stack: &Stack) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        let (hub, opens) = (stack.hub.clone(), desktop::Opens::WhereItWasLeft);
        let opening = self.cx.update(|cx| desktop::open_main_window(hub, None, opens, cx));
        (self.handle, self.view) = self.cx.foreground_executor().block_test(opening).unwrap();
        self.seen_approval = Seq::default();
        self.wait("the app to connect", |ui| ui.view().is_connected());
    }

    pub(crate) fn first_repo_id(&self) -> RepoId {
        self.view().records().repos()[0].id.clone()
    }

    pub(crate) fn worktree(&self, id: &WorkspaceId) -> PathBuf {
        let view = self.view();
        let workspace = view.records().workspace(id).unwrap();
        PathBuf::from(workspace.path.clone().unwrap())
    }
}
