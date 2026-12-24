#![cfg(test)]

use desktop::new_workspace::NewWorkspaceDialog;
use gpui_kit::{AppContext as _, Entity, SharedString};
use protocol::model::WorkspaceId;

use super::{Ui, after_every_workspace, project_row};

impl Ui<'_> {
    pub(crate) fn open_new_workspace(&mut self) {
        let project = self.first_project_id();
        self.hover(project_row(&project));
        let id = format!("new-in-{project}");
        self.click(SharedString::from(id));
        self.wait("the new-workspace dialog", Ui::has_dialog);
    }

    /// The dialog keeps its draft when it closes, so it holds nothing unless the test typed in it before.
    pub(crate) fn new_workspace(&mut self) -> WorkspaceId {
        self.open_new_workspace();
        self.create_workspace()
    }

    /// Creates the workspace once the clock has passed every workspace's last activity, so the new one is the newest.
    pub(crate) fn create_workspace(&mut self) -> WorkspaceId {
        let before = self.view().records().workspaces().len();
        after_every_workspace(self);
        self.wait("the new-workspace create button to come on", |ui| ui.on("new-workspace-create"));
        self.click("new-workspace-create");
        self.wait_for_a_new_workspace(before)
    }

    pub(crate) fn wait_for_a_new_workspace(&mut self, before: usize) -> WorkspaceId {
        self.wait("the new workspace", |ui| {
            ui.view().records().workspaces().len() > before && ui.transcript().is_some() && ui.is_free()
        });
        self.view().selected().cloned().unwrap()
    }

    /// A test's clock stands still, so until then the keys stay with the dialog, which isn't drawn.
    pub(crate) fn wait_out_the_dialog_going(&mut self) {
        self.cx.executor().advance_clock(*gpui_kit::component::dialog::ANIMATION_DURATION);
        self.frame();
    }

    pub(crate) fn dialog(&self) -> Entity<NewWorkspaceDialog> {
        self.view().new_workspace.clone().expect("the dialog has been opened")
    }

    pub(crate) fn dialog_text(&self) -> String {
        self.cx.read_entity(&self.dialog(), NewWorkspaceDialog::prompt_text)
    }

    /// The names of what's attached in the dialog, in order.
    pub(crate) fn dialog_attached(&self) -> Vec<String> {
        self.cx.read_entity(&self.dialog(), |d, _| d.attached_names())
    }

    pub(crate) fn dialog_planning(&self) -> bool {
        self.cx.read_entity(&self.dialog(), |d, _| d.mode()).is_some_and(|mode| mode.plan)
    }
}
