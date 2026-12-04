//! With no world, the gallery's app has no hub, so it finds it stopped as it tries again. A world's hub is the
//! one the gallery runs itself, which nothing stops, so the app is shown it stopped.

#![cfg(test)]

use desktop::app::{Linking, StoppedHub};

use super::Driver;
use crate::support::{SERVICE, install_a_service};

impl Driver {
    /// Holds the hub as Stop Hub does before it stops it, then has the app try the hub again, as Try again does.
    pub(super) fn stop_the_hub(&mut self) {
        self.hub.stopped.hold();
        self.find_it_stopped(StoppedHub::Own);
    }

    /// Nothing has started the service, so trying the hub again finds it stopped.
    pub(super) fn stop_the_service(&mut self) {
        install_a_service(&self.hub.paths, &self.dir.join(SERVICE));
        self.find_it_stopped(StoppedHub::Service(local_hub::service::Manager::Launchd));
    }

    fn find_it_stopped(&mut self, stopped: StoppedHub) {
        if self.cx.update(|cx| matches!(self.view.read(cx).linking(), Linking::Ready)) {
            let view = self.view.clone();
            self.cx.update(|cx| view.update(cx, |view, cx| view.show_stopped(stopped, cx)));
            return;
        }
        self.click("try-hub-again");
        self.wait(
            "the app to find the hub stopped",
            |view, _| matches!(view.linking(), Linking::Stopped(s) if *s == stopped),
        );
    }
}
