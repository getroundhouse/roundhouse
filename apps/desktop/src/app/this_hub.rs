//! Stopping this machine's hub holds the app back from starting another, so it stays stopped until someone starts it.

use gpui_kit::Context;
use protocol::client::{HubStart, HubStatus, admin};

use super::restarts::stopping_note;
use super::{Agents, AppView, Linking};
use crate::asking::{self, Question};

impl AppView {
    /// Reads the hub's status on its own connection, and gives it to `then`. Across a break, it's the status the hub
    /// gave as the app tried, and it's `None` while there's no hub, or the hub didn't answer, as one that's going
    /// doesn't.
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
        self.stop_then_connect(cx, move |paths| {
            // A hub that didn't stop is still running, and the app shows why rather than that it's stopped.
            local_hub::stop_hub_if_still(paths, pid).inspect_err(|_| stopped.release())
        });
    }

    /// One that keeps its workers stops nothing, so it goes at once. Otherwise the app asks first when something is
    /// running on it.
    pub(crate) fn restart_this_hub(&mut self, cx: &mut Context<Self>) {
        self.read_the_hub(cx, |t, status, cx| {
            let Some(status) = status.filter(|status| status.start() == HubStart::OnDemand) else { return };
            if status.keeps_workers {
                return t.stop_then_connect(cx, |paths| local_hub::admin(paths)?.restart().map(drop));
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

    pub(crate) fn hub_version(&self) -> Option<String> {
        self.is_connected().then(|| self.linked.hub_version())
    }

    pub(crate) fn agents_at_work(&self) -> usize {
        let chats = self.records.every_session().map(|chat| (chat.status, chat.background_tasks.as_slice()));
        let Agents { working, waiting_on_you } = Agents::of(chats);
        working + waiting_on_you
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
