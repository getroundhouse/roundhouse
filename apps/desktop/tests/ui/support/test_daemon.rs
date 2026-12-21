#![cfg(test)]

use std::path::PathBuf;

use client_core::Connection;
use client_dial::ClientRuntime;
use desktop::app::HubSource;
use gpui_kit::TestAppContext;
use local_hub::{Daemon, StartedHubs};
use process::testing::WholeEnvironment;
pub(crate) use process::testing::git;
use tempfile::TempDir;

use super::Ui;
use super::daemons::{daemon_for_tests, hub_environment};

pub(crate) struct TestDaemon {
    pub(crate) dir: TempDir,
    pub(crate) hub: HubSource,
    /// Whoever asks the daemon to start them, so the test daemon stops them as it goes.
    pub(super) started: StartedHubs,
    /// Kept last so `Drop` stops the hubs on this runtime before shutting the runtime down.
    pub(super) runtime: ClientRuntime,
}

impl TestDaemon {
    pub(crate) fn new() -> Self {
        Self::in_environment(&hub_environment())
    }

    /// For a test that kills the hub, so the worker it leaves finds it gone sooner.
    pub(crate) fn quick_to_find_hub_gone() -> Self {
        Self::quick_to_find_hub_gone_in(hub_environment())
    }

    /// As [`Self::quick_to_find_hub_gone`], for a test that has added to its `environment`.
    pub(crate) fn quick_to_find_hub_gone_in(mut environment: WholeEnvironment) -> Self {
        let (key, value) = worker::Timers::QUICK_TO_FIND_ONE_GONE.env();
        environment.set(key, value);
        Self::in_environment(&environment)
    }

    /// [`hub_environment`] gives `environment` with what a test adds.
    pub(crate) fn in_environment(environment: &WholeEnvironment) -> Self {
        super::client_key::keep_this_processs_client_key_apart();
        let dir = process::testing::tmp_dir("ahui-");
        let root = dir.path();
        process::testing::repository_with_a_commit(&root.join("repo"));
        let paths = protocol::paths::resolve(|name| match name {
            protocol::paths::ENV_HOME => Some(root.join("home").to_string_lossy().into_owned()),
            protocol::paths::ENV_WORKSPACES => Some(root.join("workspaces").to_string_lossy().into_owned()),
            other => std::env::var(other).ok(),
        })
        .unwrap();
        // So the first hub the app starts opens a store that has run every migration, rather than running them all on
        // nothing, which no test here is about.
        hub::store::give_a_migrated_database(&paths);
        let started = StartedHubs::default();
        let runtime = ClientRuntime::new("test-desktop-daemon").unwrap();
        let daemon = Daemon::in_place(daemon_for_tests()).in_environment(environment.vars());
        let mut hub =
            HubSource::local(runtime.handle().clone(), paths, daemon.recording(&started), protocol::Build::UNSTAMPED);
        hub.build_number = None;
        // The daemon's, which was compiled with the same stamp as this test.
        hub.build_version = protocol::this_build!().version();
        Self { dir, hub, started, runtime }
    }

    pub(crate) fn runtime(&self) -> &tokio::runtime::Handle {
        self.runtime.handle()
    }

    pub(crate) fn repo(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    /// A connection to the hub, for setting things up and checking them from outside the app.
    pub(crate) fn client(&self) -> Connection {
        local_hub::connect_or_start(self.runtime.handle(), &self.hub.paths, self.hub.daemon().unwrap(), "test").unwrap()
    }

    pub(crate) fn settings_file(&self) -> PathBuf {
        self.hub.paths.data_dir.join("settings.json")
    }
}

impl<'a> Ui<'a> {
    pub(crate) fn open(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> Self {
        let mut ui = Self::open_without_waiting(cx, daemon);
        ui.wait_to_connect();
        ui
    }

    /// What a build says of its checkout is tested on an in-memory hub.
    pub(crate) fn open_without_waiting(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> Self {
        Self::open_window(cx, daemon.hub.clone(), None)
    }
}

pub(crate) fn commit_settings(daemon: &TestDaemon, toml: &str) {
    let dir = daemon.repo().join(".conductor");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.toml"), toml).unwrap();
    git(&daemon.repo(), &["add", "."]);
    git(&daemon.repo(), &["commit", "-qm", "settings"]);
}
