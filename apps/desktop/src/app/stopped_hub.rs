//! This machine's hub, which someone stopped from the app, which starts no hub in its place until someone asks. The
//! workspace showing stays on screen, as it does while the app connects again, with a strip along the window's top
//! that says the hub is stopped, with Start. With no workspace to show, a pane says so in its place.

use gpui_kit::{AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, div};

use super::{AppView, Linking};
use crate::names::THIS_MACHINE;
use crate::sides::{self, AtTheTop};

/// What shows in place of a workspace while this machine's hub is stopped and there's none to show, with Start.
pub(super) fn pane(cx: &mut Context<AppView>) -> AnyElement {
    let start = look::button("start-hub", look::ButtonKind::Main, look::ControlSize::Large, "Start the hub")
        .on_click(cx.listener(|t, _, _, cx| t.start_this_hub(cx)));
    look::empty(look::EmptyKind::Missing, format!("{THIS_MACHINE}'s hub is stopped"))
        .says("Its workspaces and chats show again once it's started.")
        .answer(start)
        .into_any_element()
}

impl AppView {
    /// The strip along the window's top that says this machine's hub is stopped, with Start, while what's on screen
    /// stays, rather than the pane. Clear of the window's buttons when it's `at_the_top`, with nothing above it.
    pub(super) fn stopped_strip(&self, at_the_top: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(self.linking(), Linking::Stopped) || self.pane_to_draw().is_none() {
            return None;
        }
        let start = look::button("start-hub-strip", look::ButtonKind::Borderless, look::ControlSize::Small, "Start")
            .on_click(cx.listener(|t, _, _, cx| t.start_this_hub(cx)));
        let strip = look::banner(look::BannerKind::Note).id("stopped-strip");
        let strip = if at_the_top {
            let clear = sides::clearance(AtTheTop::AboveTheHeader, cx);
            strip.clear(clear.start, clear.end)
        } else {
            strip
        };
        let says = format!("{THIS_MACHINE}'s hub is stopped.");
        Some(strip.child(div().id("stopped-strip-text").child(says)).answer(start).into_any_element())
    }

    /// Lets the app start this machine's hub again, and connects, which starts it, as Start asks.
    pub(crate) fn start_this_hub(&mut self, cx: &mut Context<Self>) {
        self.hub.stopped.release();
        self.connect(cx);
    }
}
