use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, Window};
use protocol::client::HubStatus;

use super::restarts::{left_running_note, unsent_note};
use super::{AppView, Quitting};

/// The hub only when it's running and was started on demand, as the app starts one, and the quit is from the menu bar's
/// item, which can stop it.
pub(super) struct Asked {
    pub(super) unsent: (usize, usize),
    pub(super) hub: Option<HubStatus>,
}

pub(super) struct Answers {
    pub(super) quit: Box<dyn Fn(&mut App)>,
    pub(super) stop_hub: StopsHub,
    pub(super) closed: Box<dyn Fn(&mut App)>,
}

pub(super) type StopsHub = Box<dyn Fn(u32, &mut App)>;

impl Asked {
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

/// With something unsent, Keep working is what Return answers, so it loses nothing. With nothing unsent, Return quits,
/// leaving the hub running.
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
                    // Closed by the app, which runs no close handler. Keep the existing quit state and deadline while
                    // stopping the hub; a failure clears both.
                    look::close_dialog(window, cx);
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
    /// The app starts no hub meanwhile. If the hub doesn't stop, the app stays, and says why.
    pub(super) fn stop_hub_and_quit(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.quitting = Quitting::Waiting;
        self.hub.stopped.hold();
        let (runtime, paths) = (self.hub.runtime().clone(), self.hub.paths.clone());
        cx.spawn(async move |this, cx| {
            let stopping =
                cx.background_spawn(async move { local_hub::stop_hub_if_still(&runtime, &paths, pid) }).await;
            let _ = this.update(cx, |t, cx| match stopping {
                Ok(()) => {
                    if crate::updates::installs(cx).is_some() {
                        crate::updates::install(crate::updates::Relaunch::None, cx);
                    }
                    t.finish_quit(cx);
                }
                Err(e) => {
                    crate::runtime::clear_shutdown_deadline(cx);
                    t.quitting = Quitting::No;
                    t.hub.stopped.release();
                    t.show_error(client_core::refusals::couldnt("stop the hub", &e), cx);
                }
            });
        })
        .detach();
    }
}
