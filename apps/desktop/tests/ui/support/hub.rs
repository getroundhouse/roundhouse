#![cfg(test)]

use std::path::Path;
use std::process::Command;

use desktop::app::Linking;
use gpui_kit::{AppContext as _, ElementId};
use local_hub::Daemon;
use local_hub::service::launchd::launch_daemon;
use local_hub::service::{Definition, Manager, Service};
use protocol::paths::Paths;

use super::{TestDaemon, Ui, click};

/// A test's app looks for it in the test's own directory, where an app looks where launchd keeps it.
pub(crate) const SERVICE: &str = "dev.getroundhouse.hub.plist";

/// Writes a service definition at `at`, as `roundhouse hub install` writes one.
pub(crate) fn install_a_service(paths: &Paths, at: &Path) -> Definition {
    let data_dir = &paths.data_dir;
    let service = Service {
        user: "ada".to_owned(),
        program: data_dir.join("service/current/roundhoused"),
        working_dir: data_dir.clone(),
        log: paths.log.clone(),
        environment: vec![(protocol::paths::ENV_HOME, data_dir.to_string_lossy().into_owned())],
    };
    std::fs::write(at, launch_daemon(&service)).unwrap();
    Definition { manager: Manager::Launchd, path: at.to_path_buf() }
}

impl TestDaemon {
    /// Kills the hub with no chance to tidy up. Returns the pid it had.
    pub(crate) fn crash_hub(&self) -> u32 {
        let pid = local_hub::connect_local(&self.hub.paths, "test").unwrap().hub_status().unwrap().pid;
        assert!(Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap().success());
        pid
    }

    /// Gives the app a daemon that isn't there, so it can't start a hub. Returns the real one, for the test
    /// to start a hub with.
    pub(crate) fn without_a_daemon(&mut self) -> Daemon {
        std::mem::replace(self.hub.daemon_mut().unwrap(), Daemon::in_place("/nonexistent/roundhoused"))
    }

    /// There's none until [`install_a_service`] writes one where this says.
    pub(crate) fn look_for_a_service(&mut self) -> std::path::PathBuf {
        let at = self.dir.path().join(SERVICE);
        let definition = Definition { manager: Manager::Launchd, path: at.clone() };
        let daemon = self.hub.daemon_mut().unwrap();
        *daemon = daemon.clone().with_service_defined_at(definition);
        at
    }
}

impl Ui<'_> {
    /// Leaves what that starts for the next frame, so a test can stop the hub while what clicks ask for is still to be
    /// sent.
    pub(crate) fn click_and_leave(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update_window(self.handle, |_, window, cx| click(window, id, cx)).unwrap();
    }

    pub(crate) fn lose_the_hub(&mut self, daemon: &TestDaemon) {
        local_hub::stop_hub(&daemon.hub.paths).unwrap();
        self.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    }

    /// It asks with `local_hub::connect_local`, never `daemon.client()`, which would start that hub itself if it asked
    /// before the app had noticed the old one go.
    pub(crate) fn wait_for_new_hub(&mut self, daemon: &TestDaemon, pid: u32) {
        self.wait_saying(
            "a new hub",
            |ui| {
                matches!(ui.view().linking(), Linking::Ready)
                    && ui.view().hub().caught_up()
                    && local_hub::connect_local(&daemon.hub.paths, "test")
                        .is_ok_and(|c| c.hub_status().is_ok_and(|s| s.pid != pid))
            },
            |ui| {
                let linking = match ui.view().linking() {
                    Linking::Connecting => "Connecting".to_owned(),
                    Linking::Ready => "Ready".to_owned(),
                    Linking::Failed(failure) => format!("Failed({failure:?})"),
                    Linking::AcrossABreak(status) => format!("AcrossABreak(pid={})", status.pid),
                    Linking::Stopped(stopped) => format!("Stopped({stopped:?})"),
                };
                let probe =
                    local_hub::connect_local(&daemon.hub.paths, "test").and_then(|c| c.hub_status()).map(|s| s.pid);
                let log = std::fs::read_to_string(&daemon.hub.paths.log).unwrap_or_else(|e| format!("<{e}>"));
                format!("linking={linking}, old_pid={pid}, probe={probe:?}, hub.log:\n{log}")
            },
        );
    }
}
