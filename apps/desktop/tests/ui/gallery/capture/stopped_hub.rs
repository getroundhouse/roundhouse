//! This Mac's hub, stopped: the app's own, as Stop Hub leaves it, or a service's, which the gallery's app finds in its
//! own directory. With no world, the gallery's app has no hub, so it finds it stopped as it tries again. A world's hub
//! is the gallery's own, which nothing stops, so the app is shown it stopped.

#![cfg(test)]

use desktop::app::{Linking, StoppedHub};

use super::Driver;
use crate::support::{SERVICE, install_a_service};

impl Driver {
    /// Holds the app back from starting its own hub, as Stop Hub does before it stops it, and has the app try the hub
    /// again, as Try again does, so it finds its hub stopped.
    pub(super) fn stop_the_hub(&mut self) {
        self.hub.stopped.hold();
        self.find_it_stopped(StoppedHub::Own);
    }

    /// Installs a service to run the app's hub, which nothing has started, and has the app try the hub again, so it
    /// finds the service stopped.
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
