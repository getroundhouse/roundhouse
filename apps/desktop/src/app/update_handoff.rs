//! The outgoing app can still speak to its hub. After the update the new app might not be able to.

use std::time::Duration;

use gpui_kit::{AppContext as _, Context};

use super::{AppView, Quitting, hubs};
use crate::updates::{self, Relaunch};

// A quick restart can close the window before anyone could read a new label.
const SHOW_PROGRESS_AFTER: Duration = Duration::from_millis(500);

impl AppView {
    pub(crate) fn preparing_restart(&self) -> bool {
        self.quitting == Quitting::Restarting
    }

    pub(super) fn delay_restart_progress(&mut self, cx: &mut Context<Self>) {
        let delay = cx.background_executor().timer(SHOW_PROGRESS_AFTER);
        self.restart_delay = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |t, cx| {
                t.restart_delay = None;
                if t.preparing_restart() {
                    cx.notify();
                }
            });
        }));
    }

    pub(crate) fn restart_progress(&self) -> Option<&'static str> {
        (self.preparing_restart() && self.restart_delay.is_none()).then_some("Preparing to restart")
    }

    pub(crate) fn restart_button(
        &self,
        id: &'static str,
        size: look::ControlSize,
        cx: &mut Context<Self>,
    ) -> look::Button {
        let progress = self.restart_progress();
        look::button(id, look::ButtonKind::Main, size, progress.unwrap_or("Restart to update"))
            .on(self.preparing_restart() && progress.is_none())
            .waiting(progress.is_some())
            .on_click(cx.listener(|t, _, _, cx| t.restart_to_update(cx)))
    }

    /// Called after saving and any confirmation, while the window can still wait for a setup script.
    pub(super) fn install_update(&mut self, reopen: bool, cx: &mut Context<Self>) {
        if updates::installs(cx).is_none() {
            // A card can outlive the download it advertised. Report that before touching the hub.
            updates::install(Relaunch::Desktop, cx);
            crate::runtime::clear_shutdown_deadline(cx);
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
                crate::runtime::clear_shutdown_deadline(cx);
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
