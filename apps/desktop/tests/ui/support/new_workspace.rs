#![cfg(test)]

use desktop::new_workspace::NewWorkspacePane;
use gpui_kit::{AppContext as _, Entity, SharedString};
use protocol::model::{WorkspaceId, WorkspaceStatus};

use super::{Ui, after_every_workspace, project_row};

impl Ui<'_> {
    pub(crate) fn open_new_workspace(&mut self) {
        let project = self.first_project_id();
        self.hover(project_row(&project));
        let id = format!("new-in-{project}");
        self.click(SharedString::from(id));
        self.wait("the new workspace pane", |ui| ui.has("new-workspace-writing"));
    }

    /// New workspace keeps the draft when the person leaves.
    pub(crate) fn new_workspace(&mut self) -> WorkspaceId {
        self.open_new_workspace();
        self.create_workspace()
    }

    /// Creates the workspace once the clock has passed every workspace's last activity, so the new one is the newest.
    pub(crate) fn create_workspace(&mut self) -> WorkspaceId {
        let before = self.view().records().workspaces().len();
        after_every_workspace(self);
        let action = if self.has("new-workspace-empty") { "new-workspace-empty" } else { "new-workspace-create" };
        self.wait("the new workspace action to come on", |ui| ui.on(action));
        self.click(action);
        self.wait_for_a_new_workspace(before)
    }

    pub(crate) fn wait_for_a_new_workspace(&mut self, before: usize) -> WorkspaceId {
        self.wait("the new workspace", |ui| {
            let view = ui.view();
            let selected = view.selected().and_then(|id| view.records().workspace(id));
            view.records().workspaces().len() > before
                && selected.is_some_and(|row| row.status == WorkspaceStatus::Ready)
                && ui.transcript().is_some()
                && ui.is_free()
        });
        self.play(look::motion::LIFT);
        self.wait("the first chat to replace the preview", |ui| {
            ui.pane().is_some_and(|pane| ui.cx.read_entity(&pane, |pane, _| !pane.starting_chat()))
        });
        self.view().selected().cloned().unwrap()
    }

    /// A test's clock stands still, so until then the keys stay with the dialog, which isn't drawn.
    pub(crate) fn wait_out_the_dialog_going(&mut self) {
        self.cx.executor().advance_clock(*gpui_kit::component::dialog::ANIMATION_DURATION);
        self.frame();
    }

    pub(crate) fn dialog(&self) -> Entity<NewWorkspacePane> {
        self.view().new_workspace.clone().expect("New workspace has been opened")
    }

    pub(crate) fn dialog_text(&self) -> String {
        self.cx.read_entity(&self.dialog(), NewWorkspacePane::prompt_text)
    }

    /// The names of what's attached in New workspace, in order.
    pub(crate) fn dialog_attached(&self) -> Vec<String> {
        self.cx.read_entity(&self.dialog(), |d, _| d.attached_names())
    }

    pub(crate) fn dialog_planning(&self) -> bool {
        self.cx.read_entity(&self.dialog(), |d, _| d.mode()).is_some_and(|mode| mode.plan)
    }
}
