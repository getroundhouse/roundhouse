//! The workspace showing stays on screen while this machine's hub is stopped, as it does while the app connects again,
//! with a strip that says so, with Start.

use gpui_kit::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Window, div,
};
use local_hub::service::Manager;

use super::view::try_again;
use super::{AppView, Linking, StoppedHub};
use crate::names::THIS_MACHINE;
use crate::sides::{self, AtTheTop};

const KEPT_STOPPED: &str = "It's installed as a service, so the app starts none in its place.";

impl AppView {
    /// Says this computer's hub is stopped, with Start the hub, or, for a service whose manager doesn't start it for
    /// whoever asks, the command that starts it, with Try again.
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

    /// The strip that says the hub stopped, shown while what's on screen stays, rather than in place of the pane. Clear
    /// of the window's buttons when it's `at_the_top`.
    pub(super) fn stopped_strip(
        &self,
        at_the_top: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Linking::Stopped(stopped) = self.linking() else { return None };
        let stopped = *stopped;
        self.pane_to_draw()?;
        let strip = look::banner(look::BannerKind::Note).id("stopped-strip");
        let strip = if at_the_top {
            let clear = sides::clearance(AtTheTop::AboveTheHeader, window, cx);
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

    /// Connects once its hub listens, so the window doesn't show the hub as stopped again while it starts.
    fn start_service(&mut self, manager: Manager, cx: &mut Context<Self>) {
        if self.starting_service.is_some() {
            return;
        }
        let paths = self.hub.paths.clone();
        self.starting_service = Some(cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { manager.start(&paths) }).await;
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
    /// Shows the hub as `stopped`, as if the app had found it so, for a picture of a hub that nothing can stop.
    pub fn show_stopped(&mut self, stopped: StoppedHub, cx: &mut Context<Self>) {
        self.set_linking(Linking::Stopped(stopped), cx);
        cx.notify();
    }
}
