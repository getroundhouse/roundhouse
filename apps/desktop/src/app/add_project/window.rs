//! What Add project does in the window: opens the dialog, on any hub, and, on this machine's hub, the folder picker
//! from it, which adds a checkout here.

use std::rc::Rc;

use gpui_kit::{App, Context, PathPromptOptions, WeakEntity, Window};
use protocol::client::records::RepoAdd;

use super::{InPlace, Opened, open};
use crate::app::AppView;
use crate::settings::PageId;

impl AppView {
    /// Opens Add project's dialog, adding to the hub showing, with Choose a Folder… on this machine's hub. Nothing while
    /// there's no hub to add to.
    pub fn add_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_connected() {
            return;
        }
        let this = cx.weak_entity();
        let here = self.hub.remote.is_none().then(|| {
            let this = this.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, Self::add_folder);
            }) as InPlace
        });
        let connect = Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this
                .update(cx, |t, cx| t.present(cx, |t, window, cx| t.open_settings_at(Some(PageId::Git), window, cx)));
        });
        let opened = Opened { folder: here, connect };
        let adding = open(self.linked.clone(), self.records.clone(), opened, window, cx);
        self.add_project = Some(adding.downgrade());
    }

    /// Tells Add project's dialog, while it's open, of the records as they are now.
    pub(in crate::app) fn show_records_in_add_project(&self, cx: &mut Context<Self>) {
        let Some(adding) = self.add_project.as_ref().and_then(WeakEntity::upgrade) else { return };
        let records = self.records.clone();
        adding.update(cx, |adding, cx| adding.take_records(records, cx));
    }

    /// Adds the project whose checkout on this machine the person picks in the folder picker, on this machine's hub.
    fn add_folder(&mut self, cx: &mut Context<Self>) {
        if !self.is_connected() || self.hub.remote.is_some() {
            return;
        }
        let hub = self.linked.clone();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let added = hub.ask(RepoAdd { path: path.to_string_lossy().into_owned() }).recv().await;
            if let Err(e) = added {
                let _ = this.update(cx, |t, cx| t.show_error(client_core::refusals::couldnt("add that", &e), cx));
            }
        })
        .detach();
    }
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    /// Takes the hub it's connected to as the paired hub `hub`, on another machine, keeping the connection it has, for a
    /// picture of what the window offers on one, such as Add project's dialog with no folder to choose, which would
    /// otherwise take another machine's hub for real.
    pub fn as_if_paired_with(&mut self, hub: client_core::RemoteHub, cx: &mut Context<Self>) {
        self.hub.remote = Some(hub);
        cx.notify();
    }
}
