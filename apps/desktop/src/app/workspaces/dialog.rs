use gpui_kit::{App, AppContext as _, Context, Entity, WeakEntity, Window};
use protocol::model::{ProjectId, SectionId, WorkspaceId};

use crate::app::AppView;
use crate::new_workspace::{self, DialogEvent, Keeping, ModelsOffered, NewWorkspaceDialog, Offer};

impl AppView {
    /// Does nothing while another dialog is open. It opens while a workspace is being made, and its Create waits.
    pub fn open_new_workspace(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_workspace_in(project, None, window, cx);
    }

    pub(crate) fn open_new_workspace_in(
        &mut self,
        project: ProjectId,
        section: Option<SectionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if look::dialog_open(window, cx) {
            return;
        }
        let dialog = self.dialog(project.clone(), window, cx);
        let offer = self.offer(cx);
        dialog.update(cx, |dialog, cx| {
            dialog.section = section;
            dialog.set_project(project, cx);
            dialog.set_offer(offer, cx);
        });
        new_workspace::open(&dialog, closed(cx.weak_entity()), window, cx);
    }

    fn dialog(
        &mut self,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NewWorkspaceDialog> {
        if let Some(dialog) = &self.new_workspace {
            return dialog.clone();
        }
        let (offer, keeping) = (self.offer(cx), Keeping::new(self.linked.clone()));
        let dialog = cx.new(|cx| NewWorkspaceDialog::new(project, offer, keeping, window, cx));
        if let Some(kept) = self.feed().and_then(|feed| feed.snapshot().new_workspace_draft().cloned()) {
            dialog.update(cx, |dialog, cx| dialog.take_kept(kept, window, cx));
        }
        cx.subscribe_in(&dialog, window, |t, dialog, event: &DialogEvent, window, cx| match event {
            DialogEvent::ManageModels(provider, level) => {
                let models = crate::settings::ModelPage::Workspace(provider.clone(), *level);
                look::close_dialog(window, cx);
                t.open_settings_at(Some(crate::settings::PageId::Models(models)), window, cx);
            }
            DialogEvent::Create => t.create_from(dialog, window, cx),
            DialogEvent::Error(message) => t.show_error(message.clone(), cx),
        })
        .detach();
        self.new_workspace = Some(dialog.clone());
        dialog
    }

    /// If it can't be made now, what the dialog held stays in it.
    fn create_from(&mut self, dialog: &Entity<NewWorkspaceDialog>, window: &mut Window, cx: &mut Context<Self>) {
        let request = dialog.update(cx, |dialog, cx| dialog.take_request(window, cx));
        match self.create_workspace(request, cx) {
            Ok(()) => {
                dialog.update(cx, NewWorkspaceDialog::closed);
                look::close_dialog(window, cx);
                self.dialog_closed(window, cx);
            }
            Err(request) => dialog.update(cx, |dialog, cx| dialog.give_back(*request, window, cx)),
        }
    }

    fn offer(&self, cx: &App) -> Offer {
        let projects =
            self.records.projects().iter().map(|project| (project.id.clone(), project.name.clone())).collect();
        let models = ModelsOffered(self.records.clone());
        Offer { projects, can_create: self.can_create(cx), agents: self.records.agents().clone(), models }
    }

    /// Gives the new workspace dialog what it offers and its kept draft, once the window can be updated, since this can
    /// come while it's being drawn. It comes as the keeper catches up too, which can let it show a change made
    /// elsewhere that it held back.
    pub(in crate::app) fn show_kept_in_dialog(&self, cx: &mut Context<Self>) {
        let (Some(dialog), Some(feed), handle) = (self.new_workspace.clone(), self.feed(), self.window) else {
            return;
        };
        let offer = self.offer(cx);
        cx.defer(move |cx| {
            let kept = feed.snapshot().new_workspace_draft().cloned();
            let _ = handle.update(cx, |_, window, cx| {
                dialog.update(cx, |dialog, cx| {
                    dialog.set_offer(offer, cx);
                    if let Some(kept) = kept {
                        dialog.take_kept(kept, window, cx);
                    }
                });
            });
        });
    }

    pub(in crate::app) fn keep_dialog_current(&self, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.new_workspace {
            let offer = self.offer(cx);
            dialog.update(cx, |dialog, cx| dialog.set_offer(offer, cx));
        }
    }

    pub(super) fn give_back_to_dialog(&mut self, request: new_workspace::Request, cx: &mut Context<Self>) {
        let Some(dialog) = self.new_workspace.clone() else { return };
        let _ = self.window.update(cx, |_, window, cx| {
            dialog.update(cx, |dialog, cx| dialog.give_back(request, window, cx));
        });
        self.present(cx, move |_, window, cx| {
            if !look::dialog_open(window, cx) {
                new_workspace::open(&dialog, closed(cx.weak_entity()), window, cx);
            }
        });
    }

    /// Focuses the workspace's pane while the app shows it. While a dialog is open, where typing meant for it would go
    /// to the pane unseen, or Settings is, which leaves the pane undrawn, it's focused once that closes instead.
    pub(in crate::app) fn focus_pane(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut App) {
        if !self.visible || self.home_showing() {
            return;
        }
        if look::dialog_open(window, cx) || self.settings_open() {
            self.focus_once_closed = Some(id);
        } else if let Some(pane) = self.panes.get(&id) {
            pane.update(cx, |pane, cx| pane.focus_showing(window, cx));
        }
    }

    /// Closing the dialog gives focus back to what had it before, which is no longer drawn if another workspace was
    /// selected meanwhile.
    fn dialog_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.focus_once_closed.take().filter(|id| self.selected() == Some(id)) {
            self.focus_pane(id, window, cx);
        }
    }
}

/// Calls `dialog_closed` after the dialog has given focus back.
fn closed(this: WeakEntity<AppView>) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        let this = this.clone();
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |t, cx| t.dialog_closed(window, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::hubs::tests::{host, pick, remote};

    #[gpui_kit::test]
    fn a_creation_failure_keeps_its_prompt_without_opening_over_another_hub(cx: &mut gpui_kit::TestAppContext) {
        let (_dir, _runtime, window, host) = host(cx);
        let local = cx.read(|cx| host.read(cx).active());
        let dialog = cx.update(|cx| {
            window
                .update(cx, |_, window, cx| local.update(cx, |view, cx| view.dialog("repo".into(), window, cx)))
                .unwrap()
        });
        let other = pick(Some(remote("other")), window, &host, cx);
        local.update(cx, |view, cx| {
            view.give_back_to_dialog(
                new_workspace::Request::new(
                    "repo".into(),
                    protocol::prompt::Prompt::new("Returned work"),
                    protocol::model::AgentKind::Claude,
                    (None, None),
                    Some(protocol::fixtures::plan_mode()),
                ),
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    assert!(!look::dialog_open(window, cx));
                    assert!(other.read(cx).focus.is_focused(window));
                    assert_eq!(dialog.read(cx).prompt_text(cx), "Returned work");
                    assert!(!dialog.read(cx).is_shown());
                })
                .unwrap();
        });
        pick(None, window, &host, cx);
        cx.read(|cx| assert!(dialog.read(cx).is_shown()));
    }
}
