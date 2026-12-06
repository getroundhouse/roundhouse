use std::path::PathBuf;

use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{RepoId, Seq, WorkspaceId};

use client_core::fake_hub::World;

use super::{FakeHub, Stack, Ui, open_on_the_world, with_a_chat};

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
        (self.handle, self.view) = self.cx.update(|cx| desktop::open_main_window(hub, None, opens, cx)).unwrap();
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

/// Off every row, for the pointer to wait on.
pub(crate) const OFF_THE_ROWS: &str = "workspace-title";

/// The button at a workspace's row's end that archives it, which shows while the pointer is on the row.
pub(crate) fn archive_button(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("archive-{id}")))
}

/// Two workspaces in one project, each with a chat, on a fake hub.
pub(crate) fn two_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, [WorkspaceId; 2]) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let made = ["ledger", "points"].map(|name| with_a_chat(&mut world, &repo, name));
    let (fake, ui) = open_on_the_world(cx, world);
    (fake, ui, made)
}

impl Ui<'_> {
    /// By clicking its row in the sidebar.
    pub(crate) fn show_from_its_row(&mut self, id: &WorkspaceId) {
        self.click(sidebar_row(id));
        self.wait("the workspace", |ui| ui.view().selected() == Some(id) && !ui.has("home-page"));
    }

    pub(crate) fn show_home(&mut self) {
        self.click("home");
        self.wait("Home", |ui| ui.has("home-page"));
    }
}
