use std::path::Path;
use std::process::{Child, Stdio};

use client_core::Connection;
use process::testing::WholeEnvironment;
use protocol::event::ChatEvent;
use protocol::model::{ChatId, Project, Workspace};
use protocol::paths::{ENV_HOME, ENV_WORKSPACES, Paths};
use tempfile::TempDir;

const DAEMON_FOR_TESTS: &str = env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_daemon_for_tests");
const FAKE_CLAUDE: &str = env!("CARGO_BIN_FILE_FAKE_CLAUDE_fake_claude");

/// A hub for one test, with a repository, which stops with the test. It keeps its key and port through restarts, so a
/// paired phone finds it again.
pub(crate) struct TestDaemon {
    dir: TempDir,
    paths: Paths,
    hub: Option<Child>,
    runtime: client_dial::ClientRuntime,
}

impl TestDaemon {
    pub(crate) fn new() -> TestDaemon {
        let dir = process::testing::tmp_dir("phui-");
        let root = dir.path().to_path_buf();
        process::testing::repository_with_a_commit(&root.join("repo"));
        let paths = protocol::paths::resolve(|name| match name {
            ENV_HOME => Some(root.join("home").to_string_lossy().into_owned()),
            ENV_WORKSPACES => Some(root.join("workspaces").to_string_lossy().into_owned()),
            other => std::env::var(other).ok(),
        })
        .unwrap();
        let runtime = client_dial::ClientRuntime::new("test-phone-daemon").unwrap();
        let mut daemon = TestDaemon { dir, paths, hub: None, runtime };
        daemon.start_hub();
        daemon
    }

    pub(crate) fn runtime(&self) -> &tokio::runtime::Handle {
        self.runtime.handle()
    }

    pub(crate) fn telemetry_path(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("telemetry/telemetry.duckdb")
    }

    pub(crate) fn add_repo(&self) -> Project {
        test_hub::add_checkout(&self.client(), &self.dir.path().join("repo"))
    }

    pub(crate) fn workspace(&self) -> Workspace {
        test_hub::create_workspace(&self.client(), &self.add_repo().id).unwrap()
    }

    /// Starts the hub, on the port its endpoint kept if it has one.
    pub(crate) fn start_hub(&mut self) {
        let hub = environment(self.dir.path())
            .set(ENV_HOME, &self.paths.data_dir)
            .set(ENV_WORKSPACES, &self.paths.workspaces_root)
            .set(protocol::testing::ENV_TEST_WORKER, env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_worker_for_tests"))
            // No relay, which keeps the test off the internet.
            .set(protocol::testing::ENV_TEST_NO_RELAYS, "1")
            .command(DAEMON_FOR_TESTS)
            .arg("hub")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        self.hub = Some(hub);
        keep_this_processs_client_key_apart();
        waiting::thread::wait("the hub to start", || self.try_client().is_ok());
    }

    /// A restart leaves the worker and its agent running. Stop ends both.
    pub(crate) fn leave_for_restart(&mut self) {
        self.client().restart_and_wait().unwrap();
        let hub = self.hub.as_mut().unwrap();
        waiting::thread::wait("the old hub to exit", || hub.try_wait().unwrap().is_some());
        self.hub.take();
    }

    pub(crate) fn stop_hub(&mut self) {
        let Some(mut hub) = self.hub.take() else { return };
        let stopped = local_hub::stop_hub(self.runtime.handle(), &self.paths);
        // Not again in a test that failed, since a panic as it unwinds would end the run without saying why.
        assert!(stopped.is_ok() || std::thread::panicking(), "the hub didn't stop: {stopped:?}");
        waiting::thread::up_to(waiting::LIMIT, || !matches!(hub.try_wait(), Ok(None)));
        let _ = hub.kill();
        let _ = hub.wait();
    }

    pub(crate) fn client(&self) -> Connection {
        self.try_client().unwrap()
    }

    pub(super) fn recorded_events(&self, chat: &ChatId) -> Result<Vec<ChatEvent>, hub::store::StoreError> {
        hub::store::Store::recorded_events(&self.paths.database, chat)
    }

    fn try_client(&self) -> client_core::Result<Connection> {
        local_hub::connect_local(self.runtime.handle(), &self.paths, "test")
    }

    /// The link in the hub's QR code, which names where the hub is on loopback, since it has no relay.
    pub(crate) fn pairing_link(&self) -> String {
        self.client().pairing_start().unwrap().link.to_string()
    }
}

/// So the tests' connections to the hub use a key apart from the command line's.
fn keep_this_processs_client_key_apart() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        // Left, as the process ends with its tests.
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    });
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        self.stop_hub();
    }
}

/// The environment the tests run in, with its own home under `root`, so a real ~/.conductor/settings.toml or `gh`
/// login can't change what these tests do.
fn environment(root: &Path) -> WholeEnvironment {
    let (timers, short) = hub::Timers::FOR_TESTS.env();
    let (watchers, none) = hub::Watchers::NONE.env();
    let (worker_timers, worker_short) = worker::Timers::FOR_TESTS.env();
    let mut environment = WholeEnvironment::for_a_test(&root.join("user-home"));
    environment
        .put_first_on_path(process::testing::logged_out_gh())
        // Only fake Claude should be available when the hub picks a starting model.
        .set(protocol::paths::ENV_CLAUDE_BIN, FAKE_CLAUDE)
        .set(protocol::paths::ENV_CODEX_BIN, root.join("no-codex"))
        .set(protocol::paths::ENV_ANTIGRAVITY_BIN, root.join("no-antigravity"))
        .set("FAKE_CLAUDE_STATE", root.join("agent-state"))
        // So a test waits out only the time limits it's about. The hub passes the workers' on to them.
        .set(timers, short)
        // Only a test about a background watcher turns it on, so unrelated pollers don't race the test.
        .set(watchers, none)
        .set(worker_timers, worker_short)
        // So an agent started again doesn't sit through the CLI's 2 s before it asks after a task.
        .set("FAKE_CLAUDE_POLL_DEFAULT_MS", hub::Timers::FOR_TESTS.wait_poll.as_millis().to_string());
    environment
}
