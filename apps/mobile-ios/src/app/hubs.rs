//! The hubs the phone paired with: the one shown, choosing another, and forgetting one.

use gpui_kit::assets::IconName;
use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use look::Menu;
use protocol::model::HubKey;

use super::{Followed, MobileApp, Open, Pairing, Panel};
use crate::hub_link::HubLink;
use crate::vault::VaultError;

impl MobileApp {
    pub(super) fn followed(&self) -> Option<&Followed> {
        self.followed.get(&self.hubs.shown()?.hub_key)
    }

    pub(super) fn followed_mut(&mut self) -> Option<&mut Followed> {
        self.followed.get_mut(&self.hubs.shown()?.hub_key)
    }

    pub(super) fn shown_key(&self) -> Option<HubKey> {
        self.hubs.shown().map(|hub| hub.hub_key.clone())
    }

    pub(super) fn shows(&self, key: &HubKey) -> bool {
        self.hubs.shown().is_some_and(|hub| &hub.hub_key == key)
    }

    pub(super) fn link(&self) -> Option<&Entity<HubLink>> {
        self.followed().map(|followed| &followed.link)
    }

    /// The hub switcher, under the hub's name, as on the desktop.
    pub(super) fn hubs_menu(&self, cx: &Context<Self>) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
        let this = cx.weak_entity();
        let shown = self.shown_key();
        let drawer = self.drawer_header();
        let hubs: Vec<(HubKey, String)> =
            self.hubs.all().iter().map(|hub| (hub.hub_key.clone(), hub.hub_name.clone())).collect();
        move |mut menu, _, _| {
            for (key, name) in &hubs {
                let (this, key) = (this.clone(), key.clone());
                let row = look::menu_row(name.clone()).chosen(shown.as_ref() == Some(&key));
                menu = menu.row(row.on_choose(move |window, cx| {
                    let _ = this.update(cx, |app, cx| app.show_hub(&key, window, cx));
                }));
            }
            if drawer {
                let details = this.clone();
                let info = look::menu_row("Hub details").icon(IconName::Server);
                menu = menu.separator().row(info.on_choose(move |_, cx| {
                    let _ = details.update(cx, |app, cx| app.show_panel(Some(Panel::Hub), cx));
                }));
            }
            let this = this.clone();
            let pair = look::menu_row("Pair with another hub").icon(IconName::Plus);
            menu.separator().row(pair.on_choose(move |_, cx| {
                let _ = this.update(cx, |app, cx| app.show_panel(Some(Panel::Pairing), cx));
            }))
        }
    }

    /// Shows the hub's workspaces. One followed since the app started is still connected, so it shows at once.
    fn show_hub(&mut self, key: &HubKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = self.hubs.show(key).cloned() else { return };
        crate::diagnostics::show(key, cx);
        self.error = self.vault.save(&self.hubs).err().map(|e| format!("Couldn't keep which hub shows: {e}").into());
        self.cancel_search(window, cx);
        self.open = Open::default();
        if self.followed.contains_key(key) {
            // One that caught up while another showed opens where it was left now, rather than at its next change.
            self.reopen(window, cx);
        } else {
            self.follow(hub, window, cx);
        }
        cx.notify();
    }

    /// Forgets the hub shown, and shows the first left. A hub the vault couldn't forget would be followed again at the
    /// next start, so the phone stays with it.
    pub(super) fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.shown_key() else { return };
        let mut hubs = self.hubs.clone();
        hubs.forget(&key);
        if let Err(e) = self.vault.save(&hubs) {
            self.error = Some(format!("Couldn't forget the hub: {e}").into());
            cx.notify();
            return;
        }
        self.left_on(None);
        self.hubs = hubs;
        crate::diagnostics::paired(&self.hubs, cx);
        let deletion = self.pairings.forget(&key);
        self.followed.remove(&key);
        let vault = self.vault.clone();
        let cleanup = cx.background_spawn(async move {
            if deletion.is_current()
                && let Some(keys) = vault.key()?.discovery_keys()
            {
                deletion.update(&*keys, None)?;
            }
            Ok::<(), VaultError>(())
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = cleanup.await {
                let said = format!("Couldn't remove the forgotten hub's discovery key. {error}");
                let _ = this.update(cx, |app, cx| app.say(said, cx));
            }
        })
        .detach();
        self.error = None;
        self.cancel_search(window, cx);
        self.open = Open::default();
        self.pairing = Pairing::Idle;
        if let Some(next) = self.hubs.shown().cloned()
            && !self.followed.contains_key(&next.hub_key)
        {
            self.follow(next, window, cx);
        }
        cx.notify();
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn hub_shown(&self) -> Option<HubKey> {
        self.shown_key()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn workspaces_loaded_on(&self, key: &HubKey, cx: &App) -> bool {
        self.followed
            .get(key)
            .and_then(|followed| followed.link.read(cx).ready())
            .is_some_and(|hub| hub.feed.snapshot().workspaces_loaded())
    }
}
