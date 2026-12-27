use gpui_kit::{App, Context};
use protocol::client::HubStatus;
use protocol::paths::Paths;
use tokio::runtime::Handle;

use super::super::quit_question::{Asked, Exit};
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

impl AppView {
    /// A confirmed full stop applies only to the process the person was asked about.
    pub fn restart_hub(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.stop_then_connect(cx, move |runtime, paths| local_hub::stop_hub_if_still(runtime, paths, pid));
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
        stop: impl FnOnce(&Handle, &Paths) -> client_core::Result<()> + Send + 'static,
    ) {
        // Whatever was being asked about this hub is settled, including when stopping it fails.
        self.drop_restart_question(cx);
        self.progress.updating = self.restarting_pid.is_some() && !self.hub.stopped.is_held();
        self.show_connecting(cx);
        // On the link's thread, so it tries nothing until the hub has stopped.
        self.link.connect_after(move |hub| {
            stop(hub.runtime(), &hub.paths).map_err(|e| Unconnected::Failed(ConnectionFailure::Local(e.to_string())))
        });
    }

    /// Even an apparently idle hub can still be handing off a prompt.
    pub fn offer_hub_restart(&mut self, cx: &mut Context<Self>) {
        self.read_the_older_hub(cx, Self::ask_to_restart_now);
    }

    fn ask_to_restart_now(&mut self, status: HubStatus, cx: &mut Context<Self>) {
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
        if self.restarting_pid != Some(said.pid) {
            return;
        }
        let said = said.clone();
        self.read_the_older_hub(cx, move |t, now, cx| {
            if hub_source::runs_more_than(&now, &said) {
                return t.ask_to_restart_now(now, cx);
            }
            t.restart_hub(now.pid, cx);
        });
    }

    fn read_the_older_hub(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, HubStatus, &mut Context<Self>) + 'static,
    ) {
        let (true, Some(pid), None) = (self.is_connected(), self.restarting_pid, &self.asking) else {
            return;
        };
        let reading = self.linked.read_status();
        self.asking = Some(cx.spawn(async move |this, cx| {
            let status = reading.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.asking = None;
                match status {
                    Ok(status) if status.pid == pid && t.is_connected() && t.restarting_pid == Some(pid) => {
                        then(t, status, cx);
                    }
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
        self.delay_restart_progress(cx);
        cx.notify();
        self.once_kept(Quitting::Restarting, cx, move |t, (chats, comments), off, cx| {
            if off {
                return t.ask_to_quit(Asked { unsent: (chats, comments), exit: Exit::Restart }, cx);
            }
            if chats > said_chats || comments > said_comments {
                crate::runtime::clear_shutdown_deadline(cx);
                return t.ask(UpdateQuestion::Restart { chats, comments }, cx);
            }
            t.install_update(true, cx);
        });
    }

    pub fn dismiss_update_question(&mut self, cx: &mut Context<Self>) {
        crate::runtime::clear_shutdown_deadline(cx);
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
