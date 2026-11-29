//! What the app does with this machine's hub when it's the app's own, the one a client started, as the item in the menu
//! bar asks: stop it, restart it, or start it again. Stopping it holds the app back from starting another, so it stays
//! stopped until someone starts it, from the item or the window, as `stopped_hub` says.

use client_core::HubAdmin;
use gpui_kit::Context;
use protocol::client::{HubStart, HubStatus, admin};

use super::restarts::stopping_note;
use super::{Agents, AppView, Linking};
use crate::asking::{self, Question};

impl AppView {
    /// Reads the status of the hub this view is connected to, on its own connection, then does `then` with it. Across
    /// a break, where the app can't connect, it's the status the hub gave as the app tried, and it's `None` while
    /// there's no hub, or the hub didn't answer, as one that's going doesn't.
    pub(crate) fn read_the_hub(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<HubStatus>, &mut Context<Self>) + 'static,
    ) {
        if !self.is_connected() {
            let across = match &self.linking {
                Linking::AcrossABreak(status) => Some(status.clone()),
                Linking::Connecting | Linking::Ready | Linking::Failed(_) | Linking::Stopped(_) => None,
            };
            return then(self, across, cx);
        }
        let reading = self.linked.ask(admin::HubStatus);
        cx.spawn(async move |this, cx| {
            let status = reading.recv().await.ok();
            let _ = this.update(cx, |t, cx| then(t, status, cx));
        })
        .detach();
    }

    /// Stops this machine's hub, if it's the app's own, after asking when that would stop something running on it.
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

    /// Stops the hub with this `pid`, if it's still the one running, and holds the app back from starting another.
    /// Held first, since the link connects again as soon as the hub has gone.
    fn stop_this_hub_now(&mut self, pid: u32, cx: &mut Context<Self>) {
        let stopped = self.hub.stopped.clone();
        stopped.hold();
        self.stop_then_connect(cx, move |socket| {
            // A hub that didn't stop is still running, and the app shows why rather than that it's stopped.
            client_core::stop_hub_if_still(socket, pid).inspect_err(|_| stopped.release())
        });
    }

    /// Restarts this machine's hub, if it's the app's own. One that keeps its workers stops nothing, so it goes at once.
    /// One from before that stops them, so the app asks first when something is running on it, then stops it and
    /// starts one of its own, as it does across a break.
    pub(crate) fn restart_this_hub(&mut self, cx: &mut Context<Self>) {
        self.read_the_hub(cx, |t, status, cx| {
            let Some(status) = status.filter(|status| status.start() == HubStart::OnDemand) else { return };
            if status.keeps_workers {
                return t.stop_then_connect(cx, |socket| HubAdmin::connect(socket)?.restart().map(drop));
            }
            let pid = status.pid;
            let Some(stops) = stopping_note(&status) else { return t.restart_hub(pid, cx) };
            let asked = Question {
                id: "restart-hub",
                title: "Restart the hub?".into(),
                says: stops.into(),
                keep: "Cancel",
                act: "Restart",
                removes: true,
            };
            ask_in_the_window(asked, cx, move |t, cx| t.restart_hub(pid, cx));
        });
    }

    /// The version of the hub this view is connected to, while it's connected.
    pub(crate) fn hub_version(&self) -> Option<String> {
        self.is_connected().then(|| self.linked.hub_version())
    }

    /// How many of the hub's agents are at work, as its chats say, counted as the hub counts them.
    pub(crate) fn agents_at_work(&self) -> usize {
        let chats = self.records.every_session().map(|chat| (chat.status, chat.background_tasks.as_slice()));
        let Agents { working, waiting_on_you } = Agents::of(chats);
        working + waiting_on_you
    }
}

/// Brings the window back from the menu bar, and asks `asked` over it, doing `act` to the view of `cx` once it's
/// answered with acting.
fn ask_in_the_window(
    asked: Question,
    cx: &mut Context<AppView>,
    act: impl Fn(&mut AppView, &mut Context<AppView>) + 'static,
) {
    crate::menu_bar::come_back(cx);
    let view = cx.weak_entity();
    asking::ask_over_the_app(asked, cx, move |_, cx| drop(view.update(cx, |t, cx| act(t, cx))));
}
