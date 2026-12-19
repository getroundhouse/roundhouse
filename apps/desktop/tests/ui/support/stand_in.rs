//! A hub of another build, as `tools/stand-ins/stand-in-hub/` describes.

#![cfg(test)]

use std::path::PathBuf;
use std::process::{Child, Stdio};

use super::{TIMEOUT, TestDaemon, hub_environment, stand_in_hub};

/// Goes away with the test, even a failed one, since nothing else would stop it.
pub(crate) struct StandInHub(pub(crate) Child, PathBuf);

impl StandInHub {
    pub(crate) fn set_running(&self, agents: u32) {
        self.write("stand-in-running", agents);
    }

    /// Besides the one asking.
    pub(crate) fn set_requests(&self, requests: u32) {
        self.write("stand-in-requests", requests);
    }

    pub(crate) fn set_setups(&self, setups: u32) {
        self.write("stand-in-setups", setups);
    }

    pub(crate) fn hold_status(&self) {
        std::fs::write(self.1.join("stand-in-status-held"), "").unwrap();
    }

    pub(crate) fn holding_status(&self) -> bool {
        self.1.join("stand-in-status-holding").exists()
    }

    /// Lets the held status be answered, with what it read as each was asked, and the rest at once.
    pub(crate) fn answer_status(&self) {
        std::fs::remove_file(self.1.join("stand-in-status-held")).unwrap();
    }

    /// Whether it was asked to restart rather than to stop.
    pub(crate) fn restarted(&self) -> bool {
        self.1.join("stand-in-restarted").exists()
    }

    fn write(&self, file: &str, number: u32) {
        // Whole or not at all, since it may read it at any moment.
        let next = self.1.join(format!("{file}.next"));
        std::fs::write(&next, number.to_string()).unwrap();
        std::fs::rename(&next, self.1.join(file)).unwrap();
    }
}

impl Drop for StandInHub {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl TestDaemon {
    pub(crate) fn start_stand_in_hub(&self, args: &[&str]) -> StandInHub {
        let hub = hub_environment()
            .command(stand_in_hub())
            .args(args)
            .env(protocol::paths::ENV_HOME, &self.hub.paths.data_dir)
            .env(protocol::paths::ENV_WORKSPACES, &self.hub.paths.workspaces_root)
            // Keeping the test's output open would hang whatever reads it, if it were ever left running.
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut hub = StandInHub(hub, self.hub.paths.data_dir.clone());
        waiting::thread::until(TIMEOUT, "timed out waiting for it to listen", || {
            assert!(hub.0.try_wait().unwrap().is_none(), "the stand-in hub exited before it listened");
            local_hub::open_local(&self.hub.paths).is_ok()
        });
        hub
    }
}
