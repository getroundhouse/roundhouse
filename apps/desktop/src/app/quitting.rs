//! Quitting holds the main thread, so the wait doesn't need that thread. The app holds the wait rather than the view,
//! since closing the window quits, and takes the view with it. A quit macOS starts, such as from the Dock, can't be
//! held back, but saves what's typed as every other quit does.

use std::time::Instant;

use client_core::Hub;
use gpui_kit::{App, Context, Global, WeakEntity, Window};
use protocol::client::HubStatus;

use super::AppView;
use super::quit_question::{Answers, Asked, Exit};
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

/// Capture commands once per Quit, after starting file saves and before yielding. Legacy JSON
/// mutations such as prompt sends still use the command counter across connections.
pub(crate) fn wait_for_saves(mut pending: Vec<flume::Receiver<()>>, cx: &mut App) -> impl Future<Output = ()> + use<> {
    let by = crate::runtime::begin_shutdown_deadline(Timers::of(cx).keeping, cx);
    pending.extend(crate::saving::all_saved(cx));
    let tasks = crate::runtime::tasks(cx);
    if cx.has_global::<Started>() {
        let started = cx.global_mut::<Started>();
        let capture = !started.rrpc_cutoff_taken && by > Instant::now();
        started.rrpc_cutoff_taken = true;
        for hub in started.hubs.values() {
            if capture
                && let Some(tasks) = &tasks
                && let Some(drain) = hub.drain_commands()
            {
                drop(tasks.submit(async move {
                    let _ = tokio::time::timeout_at(by.into(), drain).await;
                }));
            }
            pending.push(hub.drafts().flushed());
            pending.push(hub.commands().finished());
        }
    }
    let executor = cx.background_executor().clone();
    async move {
        if let Some(tasks) = tasks {
            wait_all_on(tasks, pending, by).await;
        } else if by > Instant::now() {
            // Local preferences can be installed without opening a window or starting Tokio.
            executor
                .spawn(async move {
                    for saved in pending {
                        let _ = saved.recv_deadline(by);
                    }
                })
                .await;
        }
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
        self.once_kept(Quitting::Waiting, cx, move |t, unsent, off, cx| match (unsent, hub, off) {
            ((0, 0), None, false) => t.quit_now(cx),
            (unsent, hub, off) => t.ask_to_quit(Asked { unsent, exit: Exit::Quit { hub, off } }, cx),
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
                && !crate::permissions::check_on_close(cx)
                && self.all_unsent(cx) == (0, 0)
                && !self.has_unsaved(cx))
        {
            window_place::last_look(window, cx);
            return true;
        }
        self.quit(cx);
        false
    }

    /// Quit and Restart share one deadline across all saves. Ignore repeated requests while waiting.
    pub(super) fn once_kept(
        &mut self,
        waiting: Quitting,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, (usize, usize), bool, &mut Context<Self>) + 'static,
    ) {
        if self.quitting != Quitting::No {
            return;
        }
        self.quitting = waiting;
        let wait = wait_for_saves(self.finish_typing(cx), cx);
        let off = crate::permissions::background_off(cx);
        let by = crate::runtime::begin_shutdown_deadline(Timers::of(cx).keeping, cx);
        let deadline = cx.background_executor().timer(by.saturating_duration_since(Instant::now()));
        cx.spawn(async move |this, cx| {
            wait.await;
            // A stalled status read must not extend the deadline shared with the saves.
            let off = tokio::select! {
                biased;
                answer = off => answer,
                () = deadline => cx.update(|cx| {
                    use crate::permissions::{Permission, Standing, standing};
                    standing(Permission::Background, cx) == Some(Standing::Off)
                }),
            };
            let _ = this.update(cx, |t, cx| {
                t.quitting = Quitting::No;
                let unsent = t.all_unsent(cx);
                then(t, unsent, off, cx);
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
    pub(super) fn ask_to_quit(&mut self, asked: Asked, cx: &mut Context<Self>) {
        // From the menu bar's item, the window may be there, and it's asked over the window.
        crate::menu_bar::come_back(cx);
        let (quitting, stopping, kept) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let restart = matches!(asked.exit, Exit::Restart);
        let answers = Answers {
            quit: Box::new(move |cx| {
                drop(quitting.update(cx, |t, cx| {
                    if restart {
                        t.install_update(true, cx);
                    } else {
                        t.quit_now(cx);
                    }
                }));
            }),
            stop_hub: Box::new(move |pid, cx| drop(stopping.update(cx, |t, cx| t.stop_hub_and_quit(pid, cx)))),
            // Cancelling the dialog lets the next quit ask again.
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

pub(crate) fn watch_quit(cx: &mut App) {
    if !cx.has_global::<Started>() {
        cx.on_app_quit(on_app_quit).detach();
        cx.set_global(Started::default());
    }
}

pub(super) fn wait_for(hub: &Hub, cx: &mut Context<AppView>) {
    watch_quit(cx);
    let id = cx.entity_id();
    cx.global_mut::<Started>().hubs.insert(id, hub.clone());
}

/// GPUI calls this before dropping the windows and polls the returned wait afterward.
fn on_app_quit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    // GPUI can't run the editor callbacks that start follow-up saves here. AppTasks
    // finishes every submitted patch without the editor.
    if let Some(view) = cx.try_global::<Quits>().and_then(|quits| quits.0.upgrade()) {
        drop(view.update(cx, AppView::finish_typing));
    }
    wait_for_saves(Vec::new(), cx)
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
