//! Quitting holds the main thread, so the wait doesn't need that thread. The app holds the wait rather than the view,
//! since closing the window quits, and takes the view with it. A quit macOS starts, such as from the Dock, can't be
//! held back, but saves what's typed as every other quit does.

use std::time::Instant;

use client_core::Hub;
use gpui_kit::{App, Context, Global, WeakEntity, Window};
use protocol::client::HubStatus;

use super::AppView;
use super::quit_question::{Answers, Asked};
use crate::menu_bar::Closing;
use crate::runtime::wait_all_on;
use crate::timers::Timers;
use crate::window_place;
use crate::workspace_pane::WorkspacePane;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quitting {
    #[default]
    No,
    Waiting,
    /// An explicit Restart to update, from the moment it is chosen until the app can close.
    Restarting,
    Updating,
    Quit,
}

/// Each hub registered for quitting and whether this Quit has already captured rRPC command drains.
#[derive(Default)]
struct Started {
    hubs: std::collections::HashMap<gpui_kit::EntityId, Hub>,
    rrpc_cutoff_taken: bool,
}

impl Global for Started {}

struct Quits(WeakEntity<AppView>);

impl Global for Quits {}

pub(crate) fn quit(cx: &mut App) {
    match crate::menu_bar::closing(cx) {
        Closing::KeepsRunning => crate::menu_bar::leave(cx),
        Closing::Quits => quit_for_good(None, cx),
    }
}

/// `hub` is this machine's hub when it's running and was started on demand, as the app starts one. At once without the
/// app's view.
pub(crate) fn quit_for_good(hub: Option<HubStatus>, cx: &mut App) {
    match cx.try_global::<Quits>().and_then(|quits| quits.0.upgrade()) {
        Some(view) => view.update(cx, |view, cx| view.quit_leaving(hub, cx)),
        None => cx.quit(),
    }
}

pub(super) fn ask_first(window: &Window, cx: &mut Context<AppView>) {
    let view = cx.weak_entity();
    cx.set_global(Quits(view.clone()));
    window
        .on_window_should_close(cx, move |window, cx| view.update(cx, |t, cx| t.may_close(window, cx)).unwrap_or(true));
}

/// Requests a draft flush and returns receivers for the flush and each hub's tracked calls.
pub(crate) fn on_their_way(cx: &App) -> Vec<flume::Receiver<()>> {
    let mut pending = Vec::new();
    if let Some(started) = cx.try_global::<Started>() {
        for hub in started.hubs.values() {
            pending.push(hub.drafts().flushed());
            // A save can still be building its patch when Quit captures the rRPC drain. Remove this wait
            // once the drain and `AppTasks` cover those operations through completion (#4290).
            pending.push(hub.commands().finished());
        }
    }
    pending
}

/// Submits one bounded drain observer per hub connection to [`client_core::runtime::AppTasks`] once per Quit.
/// Later stages of the same Quit wait on `AppTasks` without resnapshotting newly admitted commands.
pub(crate) fn snapshot_rrpc_cutoff(by: Instant, cx: &mut App) {
    let Some(tasks) = crate::runtime::tasks(cx) else {
        return;
    };
    if !cx.has_global::<Started>() {
        return;
    }
    let started = cx.global_mut::<Started>();
    if started.rrpc_cutoff_taken {
        return;
    }
    started.rrpc_cutoff_taken = true;
    if by <= Instant::now() {
        return;
    }
    for drain in started.hubs.values().filter_map(Hub::drain_commands) {
        drop(tasks.submit(async move {
            let _ = tokio::time::timeout_at(by.into(), drain).await;
        }));
    }
}

pub(crate) fn clear_rrpc_cutoff(cx: &mut App) {
    if cx.has_global::<Started>() {
        cx.global_mut::<Started>().rrpc_cutoff_taken = false;
    }
}

impl AppView {
    fn all_unsent(&self, cx: &Context<Self>) -> (usize, usize) {
        super::hubs::other_views(cx.entity_id(), cx).iter().fold(self.unsent(cx), |(a, b), view| {
            let (c, d) = view.read(cx).unsent(cx);
            (a + c, b + d)
        })
    }

    /// Quitting again while it waits or asks changes nothing.
    pub fn quit(&mut self, cx: &mut Context<Self>) {
        self.quit_leaving(None, cx);
    }

    /// Asks first, too, whether to leave `hub` running or stop it, since quitting from the menu bar quits for good.
    pub fn quit_leaving(&mut self, hub: Option<HubStatus>, cx: &mut Context<Self>) {
        self.once_kept(Quitting::Waiting, cx, move |t, unsent, cx| match (unsent, hub) {
            ((0, 0), None) => t.quit_now(cx),
            (unsent, hub) => t.ask_to_quit(Asked { unsent, hub }, cx),
        });
    }

    /// If something would be lost, it stays open. While the app keeps running in the menu bar, the window goes there
    /// instead, and stays open for when it's brought back.
    pub(super) fn may_close(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.quitting != Quitting::Quit && crate::menu_bar::closing(cx) == Closing::KeepsRunning {
            // Once the window is done asking, since it's lent out while it does.
            cx.defer(crate::menu_bar::leave);
            return false;
        }
        if self.quitting == Quitting::Quit
            || (self.quitting == Quitting::No
                && crate::updates::installs(cx).is_none()
                && self.all_unsent(cx) == (0, 0)
                && !self.has_unsaved(cx))
        {
            window_place::last_look(window, cx);
            return true;
        }
        self.quit(cx);
        false
    }

    /// Waits for what's typed in a file to be saved, then for the drafts and commands on their way to the hub, and for
    /// what the app keeps on this device to be saved, then gives `then` what's unsent. It waits at most
    /// [`Timers::keeping`] in all, and not at all with nothing on its way. One waits at a time, so pressing Quit or
    /// Restart to update again meanwhile changes nothing.
    pub(super) fn once_kept(
        &mut self,
        waiting: Quitting,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, (usize, usize), &mut Context<Self>) + 'static,
    ) {
        if self.quitting != Quitting::No {
            return;
        }
        self.quitting = waiting;
        let typed = self.finish_typing(cx);
        let wait = Timers::of(cx).keeping;
        let by = crate::runtime::begin_shutdown_deadline(wait, cx);
        let runtime = self.hub.runtime().clone();
        // Start pending file saves and capture the rRPC cutoff synchronously before yielding.
        snapshot_rrpc_cutoff(by, cx);
        let tasks = crate::runtime::tasks(cx);
        cx.spawn(async move |this, cx| {
            // On the main thread, which each save's reply is taken on, and the save waiting behind it made.
            // Wait on the app's Tokio runtime so the deadline uses the real system clock even in tests.
            wait_all_on(&runtime, typed, None, by).await;
            let Ok(pending) = this.update(cx, |_, cx| {
                let mut pending = on_their_way(cx);
                pending.extend(crate::saving::all_saved(cx));
                pending
            }) else {
                return;
            };
            wait_all_on(&runtime, pending, tasks.as_ref(), by).await;
            let _ = this.update(cx, |t, cx| {
                t.quitting = Quitting::No;
                let unsent = t.all_unsent(cx);
                then(t, unsent, cx);
            });
        })
        .detach();
    }

    /// Whether a file tab here or in another window has something typed and not saved, which quitting saves first.
    fn has_unsaved(&self, cx: &Context<Self>) -> bool {
        let here = self.panes.values().any(|pane| pane.read(cx).has_unsaved(cx));
        here || super::hubs::other_views(cx.entity_id(), cx)
            .iter()
            .any(|view| view.read(cx).panes.values().any(|pane| pane.read(cx).has_unsaved(cx)))
    }

    /// Saves what's typed in every file tab, here and in other windows, and gives what hears once each is saved, or
    /// can't be.
    fn finish_typing(&mut self, cx: &mut Context<Self>) -> Vec<flume::Receiver<()>> {
        let mut panes: Vec<_> = self.panes.values().cloned().collect();
        for view in super::hubs::other_views(cx.entity_id(), cx) {
            panes.extend(view.read(cx).panes.values().cloned());
        }
        panes.into_iter().filter_map(|pane| pane.update(cx, WorkspacePane::finish_typing)).collect()
    }

    /// Quitting again while it asks doesn't ask twice, and once someone keeps working, quitting asks again.
    fn ask_to_quit(&mut self, asked: Asked, cx: &mut Context<Self>) {
        // From the menu bar's item, the window may be there, and it's asked over the window.
        crate::menu_bar::come_back(cx);
        let (quitting, stopping, kept) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let answers = Answers {
            quit: Box::new(move |cx| drop(quitting.update(cx, AppView::quit_now))),
            stop_hub: Box::new(move |pid, cx| drop(stopping.update(cx, |t, cx| t.stop_hub_and_quit(pid, cx)))),
            // However it's answered, after quitting if it was, so keeping working lets quitting ask again.
            closed: Box::new(move |cx| {
                drop(kept.update(cx, |t, cx| {
                    if t.quitting == Quitting::Waiting {
                        t.quitting = Quitting::No;
                        crate::runtime::clear_shutdown_deadline(cx);
                    }
                }));
            }),
        };
        let asking = self.window.update(cx, |_, window, cx| super::quit_question::ask(asked, answers, window, cx));
        if asking.is_ok() {
            self.quitting = Quitting::Waiting;
        } else {
            crate::runtime::clear_shutdown_deadline(cx);
        }
    }

    fn quit_now(&mut self, cx: &mut Context<Self>) {
        if crate::updates::installs(cx).is_some() {
            self.install_update(false, cx);
        } else {
            self.finish_quit(cx);
        }
    }

    pub(super) fn finish_quit(&mut self, cx: &mut Context<Self>) {
        self.quitting = Quitting::Quit;
        let _ = self.window.update(cx, |_, window, cx| window_place::last_look(window, cx));
        cx.quit();
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn drafts(&self) -> client_core::Drafts {
        self.linked.drafts()
    }
}

pub(super) fn wait_for(hub: &Hub, cx: &mut Context<AppView>) {
    if !cx.has_global::<Started>() {
        let app: &mut App = cx;
        app.on_app_quit(on_app_quit).detach();
        cx.set_global(Started::default());
    }
    let id = cx.entity_id();
    cx.global_mut::<Started>().hubs.insert(id, hub.clone());
}

/// GPUI calls this before dropping the windows and polls the returned wait afterward.
fn on_app_quit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    // A quit macOS starts, as at logout, comes only here, so what's typed is saved as for any quit. Its save is
    // a call started on the connection, which the wait below covers. A save that would wait behind another
    // can't go, since that needs the main thread, which this holds.
    if let Some(view) = cx.try_global::<Quits>().and_then(|quits| quits.0.upgrade()) {
        drop(view.update(cx, AppView::finish_typing));
    }
    let by = crate::runtime::begin_shutdown_deadline(Timers::of(cx).keeping, cx);
    snapshot_rrpc_cutoff(by, cx);
    let started = on_their_way(cx);
    let tasks = crate::runtime::tasks(cx);
    let executor = cx.background_executor().clone();
    async move {
        if let Some(tasks) = tasks {
            wait_all_on(tasks.handle(), started, Some(&tasks), by).await;
        } else if by > Instant::now() {
            executor.spawn(async move { crate::saving::wait_until_saved(started, by) }).await;
        }
    }
}

/// Let a test poll the same callback without racing GPUI's native shutdown timer.
#[cfg(any(test, feature = "testing"))]
pub fn native_quit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    on_app_quit(cx)
}

pub(super) fn new_window(cx: &mut App) {
    if cx.has_global::<Started>() {
        cx.set_global(Started::default());
    }
}
