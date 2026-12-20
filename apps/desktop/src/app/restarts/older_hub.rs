use std::time::Duration;

use gpui_kit::{App, Context, Task};
use protocol::client::HubStatus;
use protocol::paths::Paths;

use super::super::{AppView, ConnectionFailure, Linking, Quitting, Unconnected, hub_source};
use super::{asking, said};

/// More can be typed, or start running, while it asks, so going ahead first checks it loses no more than it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateQuestion {
    /// Loses what's typed and not sent in this many chats and comments.
    Restart { chats: usize, comments: usize },
    /// Stops what this says is running on the older hub.
    Finish(HubStatus),
}

impl UpdateQuestion {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Restart { .. } => "Restart to update?",
            Self::Finish(_) => "Restart now?",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Restart { chats, comments } => said::unsent_note(*chats, *comments, "restarting").unwrap_or_default(),
            Self::Finish(status) => said::finish_question(status),
        }
    }
}

/// How often the app looks again whether the older hub is idle, for what the records don't show, such as a request
/// ending that another client made.
pub(in super::super) const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// The look under way may have read the hub before what made it idle, so once it's back, it looks again, once,
/// however many were asked for meanwhile.
#[derive(Default)]
pub(in super::super) struct Looking {
    under_way: Option<Task<()>>,
    owed: bool,
}

impl Looking {
    pub(in super::super) fn is_active(&self) -> bool {
        self.under_way.is_some() || self.owed
    }
}

/// A hub's build can't change while it runs, so this is only found when connecting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) struct OlderHub {
    pub(in super::super) pid: u32,
    /// It keeps its workers, so the app asked it to restart as it connected, and it goes by itself once no setup
    /// script is running.
    pub(in super::super) restarting: bool,
}

impl AppView {
    /// Whenever that is, even while someone is using the app, since the restart stops nothing. The hub has the last
    /// word as it stops, since a prompt can be sent between this seeing it idle and stopping it.
    pub(in super::super) fn finish_update_when_idle(&mut self, cx: &mut Context<Self>) {
        if self.looking.under_way.is_some() {
            self.looking.owed = true;
            return;
        }
        let (true, Some(OlderHub { pid, .. })) = (self.is_connected(), self.restartable_hub) else { return };
        let build = self.hub.build_number;
        let reading = self.linked.read_status();
        self.looking.under_way = Some(cx.spawn(async move |this, cx| {
            let status = reading.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.looking.under_way = None;
                let owed = std::mem::take(&mut t.looking.owed);
                let idle = status.is_ok_and(|s| s.pid == pid && hub_source::should_replace(&s, build));
                // The dialog asking whether to restart now doesn't hold it up, since finishing an idle hub stops
                // nothing, and the dialog goes with the hub.
                if idle && t.still_finishing(pid) {
                    t.restart_hub_if_idle(cx);
                } else if owed {
                    t.finish_update_when_idle(cx);
                }
            });
        }));
    }

    /// The connection may have gone, and another hub started, while it asked or looked.
    pub(super) fn still_finishing(&self, pid: u32) -> bool {
        self.is_connected() && self.restartable_hub.is_some_and(|older| older.pid == pid)
    }

    pub(in super::super) fn keep_finishing(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK_AGAIN).await;
                if this.update(cx, Self::finish_update_when_idle).is_err() {
                    return;
                }
            }
        })
    }

    /// Restarts the hub, stopping only the one with this `pid`, the one the app asked about, so one that has started
    /// since stays.
    pub fn restart_hub(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.stop_then_connect(cx, move |paths| local_hub::stop_hub_if_still(paths, pid));
    }

    /// One that's busy after all is connected to again, and the update goes on waiting.
    pub(super) fn restart_hub_if_idle(&mut self, cx: &mut Context<Self>) {
        if !self.is_connected() {
            return;
        }
        let stopping = self.linked.stop_if_idle();
        self.stop_then_connect(cx, move |_| stopping.now().map(drop));
    }

    /// A workspace already on screen stays there, holding what it would send until the hub is back.
    pub(in super::super) fn show_connecting(&mut self, cx: &mut Context<Self>) {
        if self.is_connected() {
            self.progress.updating |= self.hub_was_updating();
        }
        if !matches!(self.linking, Linking::Connecting | Linking::Failed(ConnectionFailure::Unreachable)) {
            self.set_linking(Linking::Connecting, cx);
        }
        cx.notify();
    }

    pub(in super::super) fn stop_then_connect(
        &mut self,
        cx: &mut Context<Self>,
        stop: impl FnOnce(&Paths) -> client_core::Result<()> + Send + 'static,
    ) {
        // Whatever was being asked about this hub is settled, including when stopping it fails.
        self.drop_restart_question(cx);
        self.progress.updating = self.restartable_hub.is_some() && !self.hub.stopped.is_held();
        self.show_connecting(cx);
        // On the link's thread, so it tries nothing until the hub has stopped.
        self.link.connect_after(move |hub| {
            stop(&hub.paths).map_err(|e| Unconnected::Failed(ConnectionFailure::Local(e.to_string())))
        });
    }

    /// Asks first, from a status read now rather than when it connected. With nothing to stop there's nothing to ask.
    pub fn offer_hub_restart(&mut self, cx: &mut Context<Self>) {
        let build = self.hub.build_number;
        self.read_the_older_hub(cx, move |t, status, cx| {
            if hub_source::should_replace(&status, build) {
                t.restart_hub_if_idle(cx);
            } else {
                t.ask_to_restart_now(status, cx);
            }
        });
    }

    pub(super) fn ask_to_restart_now(&mut self, status: HubStatus, cx: &mut Context<Self>) {
        let question = UpdateQuestion::Finish(status.clone());
        self.ask(question.clone(), cx);
        self.present(cx, move |view, window, cx| {
            if view.update_question.as_ref() != Some(&question) {
                return;
            }
            let (restart, closed) = (cx.weak_entity(), cx.weak_entity());
            asking::open(
                &question,
                window,
                cx,
                move |cx| drop(restart.update(cx, |t, cx| t.finish_update_now(&status, cx))),
                move |cx| drop(closed.update(cx, Self::dismiss_update_question)),
            );
        });
    }

    /// Closing a dialog from here doesn't tell this view, as someone closing it does, so this forgets by itself.
    pub(in super::super) fn drop_restart_question(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.update_question, Some(UpdateQuestion::Finish(_))) {
            return;
        }
        self.update_question = None;
        // Once this update is over, since this can be in the middle of updating the window, which can't be asked then.
        let window = self.window;
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            if view.upgrade().is_some_and(|view| view.read(cx).visible) {
                let _ = window.update(cx, |_, window, cx| look::close_dialog(window, cx));
            }
        });
    }

    pub fn finish_update_now(&mut self, said: &HubStatus, cx: &mut Context<Self>) {
        let said = said.clone();
        self.read_the_older_hub(cx, move |t, now, cx| {
            if crate::app::hub_source::runs_more_than(&now, &said) {
                return t.ask_to_restart_now(now, cx);
            }
            t.restart_hub(now.pid, cx);
        });
    }

    pub(super) fn read_the_older_hub(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, HubStatus, &mut Context<Self>) + 'static,
    ) {
        let (true, Some(OlderHub { pid, .. }), None) = (self.is_connected(), self.restartable_hub, &self.asking) else {
            return;
        };
        let reading = self.linked.read_status();
        self.asking = Some(cx.spawn(async move |this, cx| {
            let status = reading.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.asking = None;
                match status {
                    Ok(status) if status.pid == pid && t.still_finishing(pid) => then(t, status, cx),
                    // Another hub since, which the app connects to rather than asks about.
                    Ok(_) => {}
                    Err(e) => t.show_error(client_core::refusals::couldnt("see what's running on the hub", &e), cx),
                }
            });
        }));
    }

    /// Restarts to update once what's on its way to the hub has reached it, as quitting does. When that would still
    /// lose something, the card asks first.
    pub fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        self.prepare_restart((0, 0), cx);
    }

    pub fn restart_to_update_anyway(&mut self, cx: &mut Context<Self>) {
        let Some(UpdateQuestion::Restart { chats, comments }) = self.update_question else { return };
        self.prepare_restart((chats, comments), cx);
    }

    fn prepare_restart(&mut self, (said_chats, said_comments): (usize, usize), cx: &mut Context<Self>) {
        if self.quitting != Quitting::No {
            return;
        }
        self.update_question = None;
        cx.notify();
        self.once_kept(Quitting::Restarting, cx, move |t, (chats, comments), cx| {
            if chats > said_chats || comments > said_comments {
                return t.ask(UpdateQuestion::Restart { chats, comments }, cx);
            }
            t.install_update(true, cx);
        });
    }

    pub fn dismiss_update_question(&mut self, cx: &mut Context<Self>) {
        self.update_question = None;
        cx.notify();
    }

    pub(super) fn ask(&mut self, question: UpdateQuestion, cx: &mut Context<Self>) {
        self.update_question = Some(question);
        cx.notify();
    }

    /// What's typed and attached in a composer or the new-workspace dialog isn't, once the hub has it. The dialog
    /// counts as a chat, since it's for a workspace's first chat.
    pub(in super::super) fn unsent(&self, cx: &App) -> (usize, usize) {
        let dialog = self.new_workspace.as_ref().is_some_and(|dialog| dialog.read(cx).would_lose(cx));
        let panes = self.panes.values().map(|pane| pane.read(cx).unsent(cx));
        panes.fold((usize::from(dialog), 0), |(a, b), (c, d)| (a + c, b + d))
    }
}
