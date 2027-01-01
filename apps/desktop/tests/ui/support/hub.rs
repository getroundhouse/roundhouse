#![cfg(test)]

use std::process::Command;

use desktop::app::Linking;
use desktop_scenes::support::{SERVICE, paired_hub};
use gpui_kit::{AppContext as _, ElementId};
use local_hub::Daemon;
use local_hub::service::{Definition, Manager};
use protocol::client::admin::HubStatus;

use super::{TestDaemon, Ui, click};

impl TestDaemon {
    pub(crate) fn hub_log(&self) -> String {
        std::fs::read_to_string(&self.hub.paths.log).unwrap_or_else(|e| format!("<{e}>"))
    }

    /// Kills the hub with no chance to tidy up. Returns the pid it had.
    pub(crate) fn crash_hub(&self) -> u32 {
        let pid =
            local_hub::connect_local(self.runtime.handle(), &self.hub.paths, "test").unwrap().hub_status().unwrap().pid;
        assert!(Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap().success());
        pid
    }

    /// Gives the app a daemon that isn't there, so it can't start a hub. Returns the real one, for the test
    /// to start a hub with.
    pub(crate) fn without_a_daemon(&mut self) -> Daemon {
        std::mem::replace(self.hub.daemon_mut().unwrap(), Daemon::in_place("/nonexistent/roundhoused"))
    }

    /// There's none until [`desktop_scenes::support::install_a_service`] writes one where this says.
    pub(crate) fn look_for_a_service(&mut self) -> std::path::PathBuf {
        let at = self.dir.path().join(SERVICE);
        let definition = Definition { manager: Manager::Launchd, path: at.clone() };
        let daemon = self.hub.daemon_mut().unwrap();
        *daemon = daemon.clone().with_service_defined_at(definition);
        at
    }
}

impl Ui<'_> {
    /// Draws the window as it is for another machine's hub, still on the connection it has.
    pub(crate) fn as_if_paired_with(&mut self, name: &str) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(paired_hub(name), cx)));
    }

    /// Leaves what that starts for the next frame, so a test can stop the hub while what clicks ask for is still to be
    /// sent.
    pub(crate) fn click_and_leave(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update_window(self.handle, |_, window, cx| click(window, id, cx)).unwrap();
    }

    pub(crate) fn lose_the_hub(&mut self, daemon: &TestDaemon) {
        local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
        self.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    }

    /// Ask on the window's connection. A separate probe can reach the new hub while the window still shows the
    /// old connection as ready.
    pub(crate) fn wait_for_new_hub(&mut self, daemon: &TestDaemon, pid: u32) {
        self.wait_saying(
            "a new hub",
            |ui| ui.view().is_connected() && ui.view().hub().call(HubStatus).is_ok_and(|status| status.pid != pid),
            |ui| {
                let linking = match ui.view().linking() {
                    Linking::Connecting => "Connecting".to_owned(),
                    Linking::Ready => "Ready".to_owned(),
                    Linking::Failed(failure) => format!("Failed({failure:?})"),
                    Linking::Stopped(stopped) => format!("Stopped({stopped:?})"),
                };
                let probe = local_hub::connect_local(daemon.runtime(), &daemon.hub.paths, "test")
                    .and_then(|c| c.hub_status())
                    .map(|s| s.pid);
                format!("linking={linking}, old_pid={pid}, probe={probe:?}, hub.log:\n{}", daemon.hub_log())
            },
        );
    }
}
