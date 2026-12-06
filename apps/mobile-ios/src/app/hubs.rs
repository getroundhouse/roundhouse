//! The hubs the phone paired with: the one shown, choosing another, and forgetting one.

use gpui_kit::assets::IconName;
use gpui_kit::{App, Context, Entity, Window};
use look::Menu;
use protocol::model::HubKey;

use super::{Followed, MobileApp, Open, Pairing, Panel};
use crate::hub_link::HubLink;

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
        self.error = self.vault.save(&self.hubs).err().map(|e| format!("Couldn't keep which hub shows: {e}").into());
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
        self.followed.remove(&key);
        self.error = None;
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

    /// Whether the connection to the hub `key` names has caught up, whether or not it shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn is_connected_to(&self, key: &HubKey, cx: &App) -> bool {
        self.followed.get(key).is_some_and(|followed| followed.link.read(cx).is_ready())
    }
}
