//! This machine's hub, stopped, which the app starts no hub in place of until someone asks: the app's own, which
//! someone stopped from the app, or a service's. The workspace showing stays on screen, as it does while the app
//! connects again, with a strip along the window's top that says the hub is stopped, with Start. With no workspace to
//! show, a pane says so in its place. Both are the same for either hub but for their words, and Start lets the app start
//! its own, and has the service manager start a service.

use gpui_kit::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, div,
};
use local_hub::service::Manager;

use super::view::try_again;
use super::{AppView, Linking, StoppedHub};
use crate::names::THIS_MACHINE;
use crate::sides::{self, AtTheTop};

/// What the pane and the strip say a service does, after saying the hub is stopped.
const KEPT_STOPPED: &str = "It's installed as a service, so the app starts none in its place.";

impl AppView {
    /// What shows in place of a workspace while this machine's hub is stopped and there's none to show: Start, as its
    /// main button, or, for a service whose manager doesn't start it for whoever asks, the command that starts it,
    /// with Try again.
    pub(super) fn stopped(&self, stopped: StoppedHub, cx: &mut Context<Self>) -> AnyElement {
        let shown = look::empty(look::EmptyKind::Missing, format!("{THIS_MACHINE}'s hub is stopped"));
        let shown = match stopped {
            StoppedHub::Own => shown,
            StoppedHub::Service(_) => shown.says(KEPT_STOPPED),
        }
        .says("Its workspaces and chats show again once it's started.");
        if let Some(how) = stopped.started_by_hand() {
            return shown.says(how).answer(try_again(cx)).into_any_element();
        }
        let start = look::button("start-hub", look::ButtonKind::Main, look::ControlSize::Large, "Start the hub")
            .waiting(self.starting_service.is_some())
            .on_click(cx.listener(|t, _, _, cx| t.start_this_hub(cx)));
        shown.answer(start).into_any_element()
    }

    /// The strip along the window's top that says this machine's hub is stopped, with Start, or the command that starts
    /// a service the app can't, while what's on screen stays, rather than the pane. Clear of the window's buttons when
    /// it's `at_the_top`, with nothing above it.
    pub(super) fn stopped_strip(&self, at_the_top: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Linking::Stopped(stopped) = self.linking() else { return None };
        let stopped = *stopped;
        self.pane_to_draw()?;
        let strip = look::banner(look::BannerKind::Note).id("stopped-strip");
        let strip = if at_the_top {
            let clear = sides::clearance(AtTheTop::AboveTheHeader, cx);
            strip.clear(clear.start, clear.end)
        } else {
            strip
        };
        let mut says = format!("{THIS_MACHINE}'s hub is stopped.");
        if let StoppedHub::Service(_) = stopped {
            says = format!("{says} {KEPT_STOPPED}");
        }
        if let Some(how) = stopped.started_by_hand() {
            return Some(strip.child(div().id("stopped-strip-text").child(format!("{says} {how}"))).into_any_element());
        }
        let start = look::button("start-hub-strip", look::ButtonKind::Borderless, look::ControlSize::Small, "Start")
            .waiting(self.starting_service.is_some())
            .on_click(cx.listener(|t, _, _, cx| t.start_this_hub(cx)));
        Some(strip.child(div().id("stopped-strip-text").child(says)).answer(start).into_any_element())
    }

    /// Starts this machine's hub, as Start asks, in the window or the item in the menu bar: lets the app start its own
    /// and connects, which starts it, or has the service manager start a service's.
    pub(crate) fn start_this_hub(&mut self, cx: &mut Context<Self>) {
        match self.linking {
            Linking::Stopped(StoppedHub::Service(manager)) => self.start_service(manager, cx),
            Linking::Stopped(StoppedHub::Own)
            | Linking::Connecting
            | Linking::Ready
            | Linking::Failed(_)
            | Linking::AcrossABreak(_) => {
                self.hub.stopped.release();
                self.connect(cx);
            }
        }
    }

    /// Has the service manager start the service, off the window's thread, and connects once its hub listens, so the
    /// window doesn't show the hub as stopped again while it starts. What went wrong shows above the window.
    fn start_service(&mut self, manager: Manager, cx: &mut Context<Self>) {
        if self.starting_service.is_some() {
            return;
        }
        let socket = self.hub.paths.socket.clone();
        self.starting_service = Some(cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { manager.start(&socket) }).await;
            let _ = this.update(cx, |t, cx| {
                t.starting_service = None;
                match started {
                    // The link may have connected by itself while the hub started.
                    Ok(()) if t.is_connected() => {}
                    Ok(()) => t.connect(cx),
                    Err(e) => {
                        t.show_error(format!("Couldn't start the hub: {e}"), cx);
                        // Started from the item, the window may be away in the menu bar, where this wouldn't be seen.
                        crate::menu_bar::come_back(cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    /// Shows this machine's hub as `stopped`, as if the app had found it so, for a picture of a hub that nothing can
    /// stop, as the gallery's is.
    pub fn show_stopped(&mut self, stopped: StoppedHub, cx: &mut Context<Self>) {
        self.set_linking(Linking::Stopped(stopped), cx);
        cx.notify();
    }
}
