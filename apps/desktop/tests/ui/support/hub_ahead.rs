//! The app then uses it rather than starting a hub. It's stopped with the test, even a failed one.

#![cfg(test)]

use std::process::{Child, Stdio};

use process::testing::WholeEnvironment;

use super::{TIMEOUT, TestDaemon, daemon_for_tests};

pub(crate) struct HubAhead {
    hub: Child,
    paths: protocol::paths::Paths,
    runtime: tokio::runtime::Handle,
}

impl TestDaemon {
    /// Workers get the hub's own `PATH`, as `environment` sets it, since it has no login shell to ask.
    pub(crate) fn start_hub_ahead(&self, environment: &WholeEnvironment) -> HubAhead {
        let hub = environment
            .command(daemon_for_tests())
            .args(["hub", "--on-demand"])
            .env(protocol::paths::ENV_HOME, &self.hub.paths.data_dir)
            .env(protocol::paths::ENV_WORKSPACES, &self.hub.paths.workspaces_root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (paths, runtime) = (self.hub.paths.clone(), self.runtime.handle().clone());
        waiting::thread::until(TIMEOUT, "timed out waiting for the hub to listen", || {
            local_hub::connect_local(&runtime, &paths, "test").is_ok()
        });
        HubAhead { hub, paths, runtime }
    }
}

impl Drop for HubAhead {
    /// The way the app stops a hub, so it has let go of its lock by the time the test daemon looks. Before the test
    /// daemon goes, so a stand-in the hub calls is still there as it stops.
    fn drop(&mut self) {
        let _ = local_hub::stop_hub(&self.runtime, &self.paths);
        super::stopping::stop(&mut self.hub);
    }
}
