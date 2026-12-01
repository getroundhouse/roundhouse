//! Losing the hub, and waiting for the next one.

#![cfg(test)]

use std::path::Path;
use std::process::Command;

use client_core::Connection;
use desktop::app::Linking;
use gpui_kit::{AppContext as _, ElementId};
use local_hub::Daemon;
use local_hub::service::launchd::launch_daemon;
use local_hub::service::{Definition, Manager, Service};
use protocol::paths::Paths;

use super::{Stack, Ui, click};

/// What a test's app looks for, in the test's own directory, to tell whether a service is installed to run its hub,
/// where an app looks where launchd keeps it.
pub(crate) const SERVICE: &str = "dev.getroundhouse.hub.plist";

/// A launch daemon to run the hub of `paths`, as `roundhouse hub install` writes one, at `at`.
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

impl Stack {
    /// Kills the hub the way a crash would, with no chance to tidy up. Returns the pid it had.
    pub(crate) fn crash_hub(&self) -> u32 {
        let pid = Connection::connect(&self.hub.paths.socket, "test").unwrap().hub_status().unwrap().pid;
        assert!(Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap().success());
        pid
    }

    /// Gives the app a daemon that isn't there, so it can't start a hub of its own, and waits while the test
    /// changes things. Returns the real one, for the test to start a hub with.
    pub(crate) fn without_a_daemon(&mut self) -> Daemon {
        std::mem::replace(&mut self.hub.daemon, Daemon::in_place("/nonexistent/roundhoused"))
    }

    /// Has the app find a service installed to run its hub, which nothing has started, as once someone stopped it.
    pub(crate) fn install_a_stopped_service(&mut self) {
        let definition = install_a_service(&self.hub.paths, &self.dir.path().join(SERVICE));
        self.hub.daemon = self.hub.daemon.clone().with_service_defined_at(definition);
    }

    /// Has the app look for a service in this stack's own directory, where there's none until
    /// [`install_a_service`] writes one where this says.
    pub(crate) fn look_for_a_service(&mut self) -> std::path::PathBuf {
        let at = self.dir.path().join(SERVICE);
        let definition = Definition { manager: Manager::Launchd, path: at.clone() };
        self.hub.daemon = self.hub.daemon.clone().with_service_defined_at(definition);
        at
    }
}

impl Ui<'_> {
    /// Clicks it in the window as last drawn, and leaves what that starts for the next frame to run, so a test can make
    /// several such clicks and stop the hub while what they ask for is still to be sent.
    pub(crate) fn click_and_leave(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update_window(self.handle, |_, window, cx| click(window, id, cx)).unwrap();
    }

    /// Stops the hub, and waits for the app to find it can't start another, as for a stack
    /// [`without_a_daemon`](Stack::without_a_daemon).
    pub(crate) fn lose_the_hub(&mut self, stack: &Stack) {
        client_core::stop_hub(&stack.hub.paths.socket).unwrap();
        self.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    }

    /// Waits for the app to be connected again, to a hub other than the one with this pid. It asks with
    /// `Connection::connect`, never `stack.client()`, which would start that hub itself if it asked before the app had
    /// noticed the old one go. The test would then carry on while the app was still reconnecting.
    pub(crate) fn wait_for_new_hub(&mut self, stack: &Stack, pid: u32) {
        self.wait_saying(
            "a new hub",
            |ui| {
                matches!(ui.view().linking(), Linking::Ready)
                    && Connection::connect(&stack.hub.paths.socket, "test")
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
                    Connection::connect(&stack.hub.paths.socket, "test").and_then(|c| c.hub_status()).map(|s| s.pid);
                let log = std::fs::read_to_string(&stack.hub.paths.log).unwrap_or_else(|e| format!("<{e}>"));
                format!("linking={linking}, old_pid={pid}, probe={probe:?}, hub.log:\n{log}")
            },
        );
    }
}
