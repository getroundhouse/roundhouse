//! Stopping this machine's hub holds the app back from starting another, so it stays stopped until someone starts it.

use gpui_kit::Context;
use protocol::client::{HubStart, HubStatus};

use super::AppView;
use super::restarts::stopping_note;
use crate::asking::{self, Question};

impl AppView {
    /// Only a connected hub can report what would stop.
    pub(crate) fn read_the_hub(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<HubStatus>, &mut Context<Self>) + 'static,
    ) {
        if !self.is_connected() {
            return then(self, None, cx);
        }
        let reading = self.linked.read_status();
        cx.spawn(async move |this, cx| {
            let status = reading.recv().await.ok();
            let _ = this.update(cx, |t, cx| then(t, status, cx));
        })
        .detach();
    }

    pub(crate) fn stop_this_hub(&mut self, cx: &mut Context<Self>) {
        self.read_the_hub(cx, |t, status, cx| {
            let Some(status) = status.filter(|status| status.start() == HubStart::OnDemand) else { return };
            let Some(stops) = stopping_note(&status) else { return t.stop_this_hub_now(status.pid, cx) };
            let asked = Question {
                id: "stop-hub",
                title: "Stop the hub?".into(),
                says: format!("{stops} It stays stopped until you start it.").into(),
                keep: "Cancel",
                act: "Stop",
                removes: true,
            };
            ask_in_the_window(asked, cx, move |t, cx| t.stop_this_hub_now(status.pid, cx));
        });
    }

    /// Held first, since the link connects again as soon as the hub has gone.
    fn stop_this_hub_now(&mut self, pid: u32, cx: &mut Context<Self>) {
        let stopped = self.hub.stopped.clone();
        stopped.hold();
        self.stop_then_connect(cx, move |runtime, paths| {
            // A hub that didn't stop is still running, and the app shows why rather than that it's stopped.
            local_hub::stop_hub_if_still(runtime, paths, pid).inspect_err(|_| stopped.release())
        });
    }

    pub(crate) fn restart_this_hub(&mut self, cx: &mut Context<Self>) {
        self.read_the_hub(cx, |t, status, cx| {
            if status.is_some_and(|s| s.start() == HubStart::OnDemand && s.keeps_workers) {
                t.stop_then_connect(cx, |runtime, paths| {
                    client_core::restart_hub(&local_hub::connect_running(runtime, paths, "desktop")?).map(drop)
                });
            }
        });
    }

    pub(crate) fn hub_version(&self) -> Option<String> {
        self.is_connected().then(|| self.linked.hub_version())
    }

    pub(crate) fn agents_at_work(&self) -> usize {
        self.records.every_session().filter(|chat| chat.status.counts_as_running(&chat.background_tasks)).count()
    }
}

fn ask_in_the_window(
    asked: Question,
    cx: &mut Context<AppView>,
    act: impl Fn(&mut AppView, &mut Context<AppView>) + 'static,
) {
    crate::menu_bar::come_back(cx);
    let view = cx.weak_entity();
    asking::ask_over_the_app(asked, cx, move |_, cx| drop(view.update(cx, |t, cx| act(t, cx))));
}

/// App settings refer to this machine even when showing a paired hub.
pub(crate) fn can_stop_local_hub(cx: &gpui_kit::App) -> bool {
    crate::menu_bar::keeps_running(cx)
        && super::hubs::local_view(cx).is_some_and(|local| {
            let view = local.read(cx);
            view.is_connected() && view.local_start == Some(HubStart::OnDemand)
        })
}
