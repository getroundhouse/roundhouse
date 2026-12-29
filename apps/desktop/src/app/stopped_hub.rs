//! Starting the local hub from the connection page or the hub menu.

use gpui_kit::{AnyElement, AppContext as _, Context, IntoElement as _};
use local_hub::service::Manager;

use super::view::try_again;
use super::{AppView, Linking, StoppedHub};
use crate::names::THIS_MACHINE;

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

    pub(crate) fn start_this_hub(&mut self, cx: &mut Context<Self>) {
        match self.linking {
            Linking::Stopped(StoppedHub::Service(manager)) => self.start_service(manager, cx),
            Linking::Stopped(StoppedHub::Own) | Linking::Connecting | Linking::Ready | Linking::Failed(_) => {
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
        let (runtime, paths) = (self.hub.runtime().clone(), self.hub.paths.clone());
        self.starting_service = Some(cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { manager.start(&runtime, &paths) }).await;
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
    /// Stop following the live test hub so a late Ready can't replace the stopped state in the picture.
    pub fn show_stopped(&mut self, stopped: StoppedHub, cx: &mut Context<Self>) {
        self.following = None;
        self.set_linking(Linking::Stopped(stopped), cx);
        cx.notify();
    }
}
