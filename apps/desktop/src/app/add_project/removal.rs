use client_ui::project_archive::{ArchivePrompt, remove_unfinished};
use gpui_kit::{Context, Window};
use protocol::client::records::AddTo;

use super::Adding;

impl Adding {
    pub(super) fn none_left(&self) -> bool {
        !self.remove.is_empty()
            && self.state.selected().is_empty()
            && self
                .project
                .as_ref()
                .is_some_and(|id| self.records.repositories(id).all(|r| self.remove.contains(&r.id)))
    }

    pub(super) fn confirm_edits(&self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.none_left() || self.state.adding() {
            return;
        }
        let Some(project) = self.project.as_ref().and_then(|id| self.records.project(id)) else { return };
        let edit = AddTo::Edit { id: project.id.clone(), expected: project.rev, remove: self.remove.clone(), force };
        let name = project.name.clone();
        let view = cx.weak_entity();
        look::open_dialog(window, cx, move |_, _| {
            let (view, edit) = (view.clone(), edit.clone());
            let dialog = if force { remove_unfinished(&name) } else { ArchivePrompt::Replace.dialog(&name, "") };
            dialog.on_confirm(move |window, cx| {
                let _ = view.update(cx, |this, cx| this.send(edit.clone(), window, cx));
                true
            })
        });
    }
}
