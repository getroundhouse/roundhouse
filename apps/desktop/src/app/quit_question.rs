//! The dialog that asks before quitting: about what quitting would lose that isn't sent, and, when the item in the menu
//! bar quits with this machine's hub the app's own and running, whether to leave that hub running or stop it too.

use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, Window};
use protocol::client::HubStatus;

use super::restarts::{left_running_note, unsent_note};
use super::{AppView, Quitting};

/// What quitting asks about: how many chats and comments have something it would lose, and this machine's hub, when
/// it's the app's own and running, and the quit is from the menu bar's item, which can stop it.
pub(super) struct Asked {
    pub(super) unsent: (usize, usize),
    pub(super) hub: Option<HubStatus>,
}

/// What each answer does: quitting and leaving the hub running, stopping the hub with this pid and then quitting, and
/// what's done however it's answered.
pub(super) struct Answers {
    pub(super) quit: Box<dyn Fn(&mut App)>,
    pub(super) stop_hub: StopsHub,
    pub(super) closed: Box<dyn Fn(&mut App)>,
}

/// Stops the hub with the pid it's given, then quits.
pub(super) type StopsHub = Box<dyn Fn(u32, &mut App)>;

impl Asked {
    /// What would be lost, then what's left running, in that order, since what's lost can't be had back.
    fn says(&self) -> String {
        let (chats, comments) = self.unsent;
        let unsent = unsent_note(chats, comments, "quitting");
        let left = self.hub.as_ref().map(left_running_note);
        unsent.into_iter().chain(left).collect::<Vec<_>>().join(" ")
    }

    fn loses(&self) -> bool {
        self.unsent != (0, 0)
    }
}

/// Asks "Quit Roundhouse?" over `window`, as archiving anyway does. With something unsent, Keep working is what Return
/// answers, so it loses nothing, and Quit is filled in the error's colour, since what's unsent can't be had back.
/// With nothing unsent, Return quits, leaving the hub running, which loses nothing. Stop Hub and Quit shows only with
/// a hub to stop.
pub(super) fn ask(asked: Asked, answers: Answers, window: &mut Window, cx: &mut App) {
    let answers = Rc::new(answers);
    let (says, loses) = (asked.says(), asked.loses());
    let pid = asked.hub.map(|hub| hub.pid);
    let (keep, quits) =
        if loses { ("Keep working", look::ButtonKind::Removes) } else { ("Cancel", look::ButtonKind::Main) };
    look::open_dialog(window, cx, move |_, _| {
        let large = look::ControlSize::Large;
        let mut dialog = look::dialog("Quit Roundhouse?").lead(says.clone()).closes(look::button(
            "quit-keep",
            look::ButtonKind::Edged,
            large,
            keep,
        ));
        if let Some(pid) = pid {
            let answers = answers.clone();
            let stop = look::button("quit-stop-hub", look::ButtonKind::Edged, large, "Stop Hub and Quit").on_click(
                move |_, window, cx| {
                    // Closed by the app, which runs nothing of its own, so what's done as it closes is run first, and
                    // stopping the hub then has quitting wait for it.
                    look::close_dialog(window, cx);
                    (answers.closed)(cx);
                    (answers.stop_hub)(pid, cx);
                },
            );
            dialog = dialog.answer(stop);
        }
        let (quit, closed) = (answers.clone(), answers.clone());
        let dialog = dialog
            .confirms(look::button("quit-act", quits, large, "Quit"))
            .on_confirm(move |_, cx| {
                (quit.quit)(cx);
                true
            })
            .on_close(move |_, cx| (closed.closed)(cx));
        if loses { dialog.careful() } else { dialog }
    });
}

impl AppView {
    /// Stops this machine's hub, the one with `pid` if it's still running, then quits, as Stop Hub and Quit asks. The
    /// app starts no hub meanwhile. If the hub doesn't stop, the app stays, and says why.
    pub(super) fn stop_hub_and_quit(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.quitting = Quitting::Waiting;
        self.hub.stopped.hold();
        let socket = self.hub.paths.socket.clone();
        cx.spawn(async move |this, cx| {
            let stopping = cx.background_spawn(async move { client_core::stop_hub_if_still(&socket, pid) }).await;
            let _ = this.update(cx, |t, cx| match stopping {
                Ok(()) => t.quit_now(cx),
                Err(e) => {
                    t.quitting = Quitting::No;
                    t.hub.stopped.release();
                    t.show_error(client_core::refusals::couldnt("stop the hub", &e), cx);
                }
            });
        })
        .detach();
    }
}
