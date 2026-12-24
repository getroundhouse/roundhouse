use std::rc::Rc;

use gpui_kit::{App, Context, WeakEntity, Window};

use super::{Opened, open};
use crate::app::AppView;
use crate::settings::PageId;

impl AppView {
    /// From a folder… only on this machine's hub. Nothing while there's no hub to add to.
    pub fn add_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.manage_repositories(None, window, cx);
    }

    pub(in crate::app) fn manage_repositories(
        &mut self,
        project: Option<protocol::model::ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_connected() {
            return;
        }
        let this = cx.weak_entity();
        let connect = Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |t, cx| {
                t.present(cx, |t, window, cx| t.open_settings_at(Some(PageId::Git), window, cx));
            });
        });
        let opened = Opened { local: self.hub.remote.is_none(), project, connect };
        let adding = open(self.linked.clone(), self.records.clone(), opened, window, cx);
        self.add_project = Some(adding.downgrade());
    }

    pub(in crate::app) fn show_records_in_add_project(&self, cx: &mut Context<Self>) {
        let Some(adding) = self.add_project.as_ref().and_then(WeakEntity::upgrade) else { return };
        let records = self.records.clone();
        adding.update(cx, |adding, cx| adding.take_records(records, cx));
    }
}

#[cfg(any(test, feature = "testing"))]
use {client_ui::QueryHandle, protocol::client::Outcome, protocol::client::projects::ProjectsClient};

#[cfg(any(test, feature = "testing"))]
impl AppView {
    /// The dialog can receive a folder check or intermediate progress in place of what the hub says of it.
    pub fn prepare_project_dialog(
        &self,
        update: impl FnOnce(
            &mut client_core::add_project::AddProject,
            &mut std::collections::HashMap<String, protocol::client::records::ProjectFolder>,
        ),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(dialog) = self.add_project.as_ref().and_then(WeakEntity::upgrade) {
            dialog.update(cx, |dialog, cx| {
                let mut folders = std::collections::HashMap::new();
                update(&mut dialog.state, &mut folders);
                for (path, folder) in folders {
                    let checking = path.clone();
                    let check = move |api: ProjectsClient| api.check_folder(checking.clone());
                    let read = QueryHandle::new(&dialog.hub, check, cx);
                    read.set(Outcome::Response(folder), cx);
                    dialog.folders.insert(path, read);
                }
                dialog.suggest(window, cx);
            });
        }
    }

    /// Supply a previously chosen parent folder on the hub computer.
    pub fn project_clone_folder(&self, settings: protocol::model::CloneSettings, cx: &mut App) {
        if let Some(dialog) = self.add_project.as_ref().and_then(WeakEntity::upgrade) {
            dialog.update(cx, |dialog, cx| {
                dialog.clones = Some(settings);
                cx.notify();
            });
        }
    }

    /// The gallery has no system folder picker.
    pub fn picked_project_folder(&self, path: &std::path::Path, window: &mut Window, cx: &mut App) {
        let Some(adding) = self.add_project.as_ref().and_then(WeakEntity::upgrade) else { return };
        adding.update(cx, |adding, cx| adding.picked_folder(path, window, cx));
    }

    /// Keeps the connection it has, for a picture of what the window offers on a paired hub, such as Add project's
    /// dialog with no folder to choose. The app reaches a paired hub only over the network, by a key the system's
    /// credential store keeps, and a test has neither.
    pub fn as_if_paired_with(&mut self, hub: crate::app::PairedHub, cx: &mut Context<Self>) {
        for pane in self.panes.values() {
            pane.update(cx, |pane, _| pane.hub_machine.clone_from(&hub.hub_name));
        }
        self.hub.remote = Some(hub);
        cx.notify();
    }
}
