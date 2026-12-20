//! The outgoing app can still speak to its hub. After the update the new app might not be able to.

use gpui_kit::{AppContext as _, Context};

use super::{AppView, Quitting, hubs};
use crate::updates::{self, Relaunch};

impl AppView {
    pub(crate) fn preparing_restart(&self) -> bool {
        self.quitting == Quitting::Restarting
    }

    pub(crate) fn restart_button(
        &self,
        id: &'static str,
        size: look::ControlSize,
        cx: &mut Context<Self>,
    ) -> look::Button {
        let title = if self.preparing_restart() { "Preparing to restart" } else { "Restart to update" };
        look::button(id, look::ButtonKind::Main, size, title)
            .waiting(self.preparing_restart())
            .on_click(cx.listener(|t, _, _, cx| t.restart_to_update(cx)))
    }

    /// Called after saving and any confirmation, while the window can still wait for a setup script.
    pub(super) fn install_update(&mut self, reopen: bool, cx: &mut Context<Self>) {
        if updates::installs(cx).is_none() {
            // A card can outlive the download it advertised. Report that before touching the hub.
            updates::install(Relaunch::Desktop, cx);
            self.restart_failed(cx);
            return;
        }
        self.quitting = if reopen { Quitting::Restarting } else { Quitting::Updating };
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
                        t.restart_failed(cx);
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

    fn restart_failed(&mut self, cx: &mut Context<Self>) {
        if !self.is_connected()
            && let Some(problem) = updates::problem_shown(cx)
        {
            self.show_error(format!("{}. {}", problem.summary(), problem.detail), cx);
        }
        cx.notify();
    }
}
