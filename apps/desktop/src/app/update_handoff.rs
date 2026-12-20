//! The outgoing app can still speak to its hub. After the update the new app might not be able to.

use gpui_kit::{AppContext as _, Context};

use super::{AppView, Quitting, hubs};
use crate::updates::{self, Relaunch};

impl AppView {
    /// Called after saving and any confirmation, while the window can still wait for a setup script.
    pub(super) fn install_update(&mut self, reopen: bool, cx: &mut Context<Self>) {
        if updates::installs(cx).is_none() {
            // A card can outlive the download it advertised. Report that before touching the hub.
            updates::install(Relaunch::Desktop, cx);
            return;
        }
        self.quitting = Quitting::Updating;
        let held = self.hub.stopped.is_held();
        self.hub.stopped.hold();
        let source = self.hub.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { source.retire_for_update() }).await;
            let _ = this.update(cx, |t, cx| {
                match result {
                    Ok(retired) => {
                        let relaunch = match (reopen, retired) {
                            (true, _) => Relaunch::Desktop,
                            (false, true) => Relaunch::HubOnly,
                            (false, false) => Relaunch::None,
                        };
                        if updates::install(relaunch, cx) || (!retired && !reopen) {
                            return t.finish_quit(cx);
                        }
                    }
                    Err(error) => {
                        t.show_error(client_core::refusals::couldnt("restart the hub to update", &error), cx);
                    }
                }
                // A second Quit should work even if the hub or updater is unavailable.
                updates::clear_ready(cx);
                t.quitting = Quitting::No;
                if !held {
                    t.hub.stopped.release();
                    if t.hub.remote.is_none() {
                        t.connect(cx);
                    } else if let Some(local) = hubs::local_view(cx) {
                        local.update(cx, Self::connect);
                    }
                }
            });
        })
        .detach();
    }
}
