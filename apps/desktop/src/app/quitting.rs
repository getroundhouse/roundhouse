//! Quitting once the commands started on the hub have finished, and what's typed in each chat is kept, so a prompt
//! sent or typed just before quitting still reaches it. Quitting holds the main thread, so the wait doesn't need that
//! thread. It's the app's rather than the view's, since closing the window quits, and takes the view with it. That
//! wait is short, so quitting from the menu, from Cmd-Q or by closing the window first waits a little longer for
//! what's on its way to the hub, then asks about whatever quitting would still lose. A quit macOS starts, such as from
//! the Dock, can't be held back. While the app keeps running in the menu bar, closing the window, Cmd-Q and the menu's
//! Quit leave it there instead, and only the item's Quit quits, asking as well whether to stop this machine's hub.

use std::time::Instant;

use client_core::{Commands, Drafts, Hub};
use gpui_kit::{App, AppContext as _, Context, Global, WeakEntity, Window};
use protocol::client::HubStatus;

use super::AppView;
use super::quit_question::{Answers, Asked};
use crate::menu_bar::Closing;
use crate::timers::Timers;
use crate::window_place;

/// How far quitting has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quitting {
    #[default]
    No,
    /// Waiting for what's on its way to the hub before quitting or restarting, or asking whether to quit.
    Waiting,
    /// Gone ahead, so the system quits the app from here.
    Quit,
}

/// The current connection's commands, and what keeps drafts on whichever connection there is. Commands on a
/// connection that has gone failed when it went.
struct Started(std::collections::HashMap<gpui_kit::EntityId, (Commands, Drafts)>);

impl Global for Started {}

/// The view that quitting asks first, for Quit in the menu and Cmd-Q, which aren't the view's.
struct Quits(WeakEntity<AppView>);

impl Global for Quits {}

/// Quits as [`AppView::quit`] says, as Cmd-Q and the menu's Quit do, or leaves the app in the menu bar while it keeps
/// running there.
pub(crate) fn quit(cx: &mut App) {
    match crate::menu_bar::closing(cx) {
        Closing::KeepsRunning => crate::menu_bar::leave(cx),
        Closing::Quits => quit_for_good(None, cx),
    }
}

/// Quits as [`AppView::quit_leaving`] says, asking too whether to stop `hub`, this machine's hub when it's the app's own
/// and running, as the item in the menu bar quits. At once without the app's view.
pub(crate) fn quit_for_good(hub: Option<HubStatus>, cx: &mut App) {
    match cx.try_global::<Quits>().and_then(|quits| quits.0.upgrade()) {
        Some(view) => view.update(cx, |view, cx| view.quit_leaving(hub, cx)),
        None => cx.quit(),
    }
}

/// Has Quit in the menu, Cmd-Q and closing the window go through [`AppView::quit`].
pub(super) fn ask_first(window: &Window, cx: &mut Context<AppView>) {
    let view = cx.weak_entity();
    cx.set_global(Quits(view.clone()));
    window
        .on_window_should_close(cx, move |window, cx| view.update(cx, |t, cx| t.may_close(window, cx)).unwrap_or(true));
}

impl AppView {
    fn all_unsent(&self, cx: &Context<Self>) -> (usize, usize) {
        super::hubs::other_views(cx.entity_id(), cx).iter().fold(self.unsent(cx), |(a, b), view| {
            let (c, d) = view.read(cx).unsent(cx);
            (a + c, b + d)
        })
    }

    /// Quits, as Cmd-Q, Quit in the menu and closing the window do, once what's on its way to the hub has reached it,
    /// as [`Self::once_kept`] waits for, or else once the person says to.
    /// Quitting again while it waits or asks changes nothing.
    pub fn quit(&mut self, cx: &mut Context<Self>) {
        self.quit_leaving(None, cx);
    }

    /// Quits as [`Self::quit`] does, and asks first, too, whether to leave `hub` running or stop it, when it's this
    /// machine's hub and the app's own, as the item in the menu bar does, since quitting from there quits for good.
    pub fn quit_leaving(&mut self, hub: Option<HubStatus>, cx: &mut Context<Self>) {
        self.once_kept(cx, move |t, unsent, cx| match (unsent, hub) {
            ((0, 0), None) => t.quit_now(cx),
            (unsent, hub) => t.ask_to_quit(Asked { unsent, hub }, cx),
        });
    }

    /// Whether the window can close at once, which quits the app, because nothing would be lost. If something would,
    /// it stays open, and quitting goes as [`Self::quit`] says. While the app keeps running in the menu bar, the window
    /// goes there instead, and stays open for when it's brought back.
    pub(super) fn may_close(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.quitting != Quitting::Quit && crate::menu_bar::closing(cx) == Closing::KeepsRunning {
            // Once the window is done asking, since it's lent out while it does.
            cx.defer(crate::menu_bar::leave);
            return false;
        }
        if self.quitting == Quitting::Quit || self.all_unsent(cx) == (0, 0) {
            window_place::last_look(window, cx);
            return true;
        }
        self.quit(cx);
        false
    }

    /// Waits, at most [`Timers::keeping`], for what's been typed and attached to reach the hub, and for prompts and other
    /// calls on their way there, then hands `then` how many chats and comments still have something that going ahead
    /// would lose. With nothing on its way, there's no wait. One waits at a time, so pressing Quit or Restart to update
    /// again meanwhile changes nothing.
    pub(super) fn once_kept(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, (usize, usize), &mut Context<Self>) + 'static,
    ) {
        if self.quitting != Quitting::No {
            return;
        }
        self.quitting = Quitting::Waiting;
        let pending: Vec<_> = cx.try_global::<Started>().map_or_else(Vec::new, |started| {
            started.0.values().map(|(commands, drafts)| (drafts.flushed(), commands.finished())).collect()
        });
        let wait = Timers::of(cx).keeping;
        cx.spawn(async move |this, cx| {
            // On one of the executor's threads rather than racing a timer, since a test's timers only move when the
            // test moves its clock.
            cx.background_spawn(async move {
                let by = Instant::now() + wait;
                for (flushed, finished) in pending {
                    let _ = flushed.recv_deadline(by);
                    let _ = finished.recv_deadline(by);
                }
            })
            .await;
            let _ = this.update(cx, |t, cx| {
                t.quitting = Quitting::No;
                let unsent = t.all_unsent(cx);
                then(t, unsent, cx);
            });
        })
        .detach();
    }

    /// Asks in a dialog, as [`super::quit_question`] says. Quitting again while it asks doesn't ask twice, and once
    /// someone keeps working, quitting asks again.
    fn ask_to_quit(&mut self, asked: Asked, cx: &mut Context<Self>) {
        // From the menu bar's item, the window may be there, and it's asked over the window.
        crate::menu_bar::come_back(cx);
        let (quitting, stopping, kept) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let answers = Answers {
            quit: Box::new(move |cx| drop(quitting.update(cx, AppView::quit_now))),
            stop_hub: Box::new(move |pid, cx| drop(stopping.update(cx, |t, cx| t.stop_hub_and_quit(pid, cx)))),
            // However it's answered, after quitting if it was, so keeping working lets quitting ask again.
            closed: Box::new(move |cx| {
                drop(kept.update(cx, |t, _| {
                    if t.quitting == Quitting::Waiting {
                        t.quitting = Quitting::No;
                    }
                }));
            }),
        };
        let asking = self.window.update(cx, |_, window, cx| super::quit_question::ask(asked, answers, window, cx));
        if asking.is_ok() {
            self.quitting = Quitting::Waiting;
        }
    }

    pub(super) fn quit_now(&mut self, cx: &mut Context<Self>) {
        self.quitting = Quitting::Quit;
        let _ = self.window.update(cx, |_, window, cx| window_place::last_look(window, cx));
        cx.quit();
    }

    /// What keeps drafts on the hub, for a test to wait until nothing is waiting to be kept.
    #[cfg(any(test, feature = "testing"))]
    pub fn drafts(&self) -> Drafts {
        self.linked.drafts()
    }
}

/// Has quitting wait for what's asked of `hub`, on every connection, and for what's typed to be kept.
pub(super) fn wait_for(hub: &Hub, cx: &mut Context<AppView>) {
    if !cx.has_global::<Started>() {
        let app: &mut App = cx;
        app.on_app_quit(|cx| {
            let started: Vec<_> = cx.try_global::<Started>().map_or_else(Vec::new, |started| {
                started.0.values().map(|(commands, drafts)| (commands.finished(), drafts.flushed())).collect()
            });
            async move {
                for (finished, flushed) in started {
                    let _ = flushed.recv_async().await;
                    let _ = finished.recv_async().await;
                }
            }
        })
        .detach();
    }
    let id = cx.entity_id();
    let mut pending =
        cx.try_global::<Started>().map_or_else(std::collections::HashMap::new, |started| started.0.clone());
    pending.insert(id, (hub.commands(), hub.drafts()));
    cx.set_global(Started(pending));
}

/// A new window has no outstanding work from views in a window that has closed.
pub(super) fn new_window(cx: &mut App) {
    if cx.has_global::<Started>() {
        cx.set_global(Started(std::collections::HashMap::new()));
    }
}
