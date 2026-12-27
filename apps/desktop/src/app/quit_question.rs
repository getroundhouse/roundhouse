use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, ParentElement as _, Window};
use look::{ButtonKind, ControlSize, Dialog, DialogWidth, RowSize};
use protocol::client::HubStatus;

use super::restarts::{left_running_note, unsent_note};
use super::{AppView, Quitting};
use crate::permissions;

pub(super) enum Exit {
    /// Only the menu bar's Quit can also stop the hub it found running on demand.
    Quit { hub: Option<HubStatus>, off: bool },
    /// Restarts without a background warning have their own question in the update card.
    Restart,
}

pub(super) struct Asked {
    pub(super) unsent: (usize, usize),
    pub(super) exit: Exit,
}

pub(super) struct Answers {
    pub(super) quit: Box<dyn Fn(&mut App)>,
    pub(super) stop_hub: StopsHub,
    pub(super) closed: Box<dyn Fn(&mut App)>,
}

pub(super) type StopsHub = Box<dyn Fn(u32, &mut App)>;

impl Asked {
    fn pid(&self) -> Option<u32> {
        match &self.exit {
            Exit::Quit { hub, .. } => hub.as_ref().map(|hub| hub.pid),
            Exit::Restart => None,
        }
    }

    fn says(&self, stop: bool) -> String {
        let going = match self.exit {
            Exit::Quit { .. } => "quitting",
            Exit::Restart => "restarting",
        };
        let note = match &self.exit {
            Exit::Restart => Some(
                "Roundhouse can’t run in the background. If you restart to update, macOS may stop agents on this Mac."
                    .to_owned(),
            ),
            Exit::Quit { .. } if stop => Some(
                "Roundhouse will stop the hub on this Mac. Its agents will stop and its terminals will close."
                    .to_owned(),
            ),
            Exit::Quit { off: true, .. } => Some(
                "Roundhouse can’t run in the background. If you quit, macOS may stop agents on this Mac.".to_owned(),
            ),
            Exit::Quit { hub, .. } => hub.as_ref().map(left_running_note),
        };
        let unsent = unsent_note(self.unsent.0, self.unsent.1, going);
        unsent.into_iter().chain(note).collect::<Vec<_>>().join(" ")
    }

    fn dialog(&self, stop: Rc<Cell<bool>>, answers: &Rc<Answers>, window: &Window, cx: &App) -> Dialog {
        let checked = stop.get();
        let off = !matches!(self.exit, Exit::Quit { off: false, .. });
        let (title, action) = match self.exit {
            Exit::Restart => ("Restart to update?", "Restart to update"),
            Exit::Quit { .. } if checked => ("Quit Roundhouse?", "Stop Hub and Quit"),
            Exit::Quit { .. } => ("Quit Roundhouse?", "Quit"),
        };
        let mut dialog = look::dialog(title).lead(self.says(checked));
        let large = ControlSize::Large;
        let menu = self.pid().is_some() && permissions::HAS_PERMISSIONS;
        if menu || off {
            dialog = dialog.width(DialogWidth::Wide);
        }
        if menu {
            const LABEL: &str = "Also stop the hub and its agents";
            let row = look::list_row("quit-stop-hub", RowSize::Regular)
                .button(LABEL)
                .child(look::checkbox(checked, window, cx))
                .child(LABEL)
                .on_click(move |_, window, _| {
                    stop.set(!checked);
                    window.refresh();
                });
            dialog = dialog.child(row);
        }
        if off && !checked {
            let answers = answers.clone();
            let settings = look::button("login-items", ButtonKind::Outlined, large, "Open System Settings").on_click(
                move |_, window, cx| {
                    look::close_dialog(window, cx);
                    (answers.closed)(cx);
                    permissions::open_login_items(cx);
                },
            );
            dialog = dialog.start(settings);
        }
        let cancel = if self.unsent == (0, 0) { "Cancel" } else { "Keep working" };
        dialog = dialog.closes(look::button("quit-keep", ButtonKind::Edged, large, cancel));
        if !menu && let Some(pid) = self.pid() {
            let answers = answers.clone();
            let stop = look::button("quit-stop-hub", ButtonKind::Edged, large, "Stop Hub and Quit").on_click(
                move |_, window, cx| {
                    look::close_dialog(window, cx);
                    (answers.stop_hub)(pid, cx);
                },
            );
            dialog = dialog.answer(stop);
        }
        if checked || off || self.unsent != (0, 0) {
            dialog.confirms(look::button("quit-act", ButtonKind::Removes, large, action)).careful()
        } else {
            dialog.confirms(look::button("quit-act", ButtonKind::Main, large, action))
        }
    }
}

pub(super) fn ask(asked: Asked, answers: Answers, window: &mut Window, cx: &mut App) {
    let answers = Rc::new(answers);
    let stop = Rc::new(Cell::new(false));
    look::open_dialog(window, cx, move |window, cx| {
        let dialog = asked.dialog(stop.clone(), &answers, window, cx);
        let stopping = asked.pid().filter(|_| stop.get());
        let (quit, closed) = (answers.clone(), answers.clone());
        // The dialog also calls on_close after confirmation. Stopping a hub still owns the quit deadline then.
        let confirmed = Rc::new(Cell::new(false));
        let going = confirmed.clone();
        dialog
            .on_confirm(move |_, cx| {
                going.set(true);
                if let Some(pid) = stopping {
                    (quit.stop_hub)(pid, cx);
                } else {
                    (quit.quit)(cx);
                }
                true
            })
            .on_close(move |_, cx| {
                if !confirmed.get() {
                    (closed.closed)(cx);
                }
            })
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
