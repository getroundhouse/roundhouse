use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

use client_core::Connection;
use process::testing::WholeEnvironment;
use protocol::model::{Repo, Workspace};
use protocol::paths::{ENV_HOME, ENV_WORKSPACES, Paths};
use tempfile::TempDir;

use super::phone::TIMEOUT;

/// The hub and the fake agent live in other packages, so `cargo test -p mobile-ios` wouldn't otherwise build them.
fn binaries() -> &'static Path {
    process::testing::stand_ins()
}

/// A hub for one test, with a repository, which stops with the test. It keeps its key and port through restarts, so a
/// paired phone finds it again.
pub(crate) struct Stack {
    dir: TempDir,
    paths: Paths,
    hub: Option<Child>,
}

impl Stack {
    pub(crate) fn new() -> Stack {
        let dir = process::testing::tmp_dir("phui-");
        let root = dir.path().to_path_buf();
        process::testing::repository_with_a_commit(&root.join("repo"));
        let paths = protocol::paths::resolve(|name| match name {
            ENV_HOME => Some(root.join("home").to_string_lossy().into_owned()),
            ENV_WORKSPACES => Some(root.join("workspaces").to_string_lossy().into_owned()),
            other => std::env::var(other).ok(),
        })
        .unwrap();
        let mut stack = Stack { dir, paths, hub: None };
        stack.start_hub();
        stack
    }

    pub(crate) fn add_repo(&self) -> Repo {
        self.client().repo_add(self.dir.path().join("repo").to_str().unwrap()).unwrap()
    }

    /// A file the fake agent's `hang-until:` waits for, until it's made.
    pub(crate) fn gate(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub(crate) fn workspace(&self) -> Workspace {
        self.client().workspace_create(&self.add_repo().id, None, None, None).unwrap()
    }

    /// Starts the hub, on the port its endpoint kept if it has one.
    pub(crate) fn start_hub(&mut self) {
        let hub = environment(self.dir.path())
            .set(ENV_HOME, &self.paths.data_dir)
            .set(ENV_WORKSPACES, &self.paths.workspaces_root)
            // No relay, which keeps the test off the internet.
            .set(protocol::testing::ENV_TEST_NO_RELAYS, "1")
            .command(binaries().join("daemon_for_tests"))
            .arg("hub")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        self.hub = Some(hub);
        keep_this_processs_client_key_apart();
        waiting::thread::until(TIMEOUT, "timed out waiting for the hub to start", || {
            local_hub::connect_dialed(&self.paths, "test").is_ok()
        });
    }

    pub(crate) fn stop_hub(&mut self) {
        let Some(mut hub) = self.hub.take() else { return };
        let stopped = local_hub::stop_hub(&self.paths);
        // Not again in a test that failed, since a panic as it unwinds would end the run without saying why.
        assert!(stopped.is_ok() || std::thread::panicking(), "the hub didn't stop: {stopped:?}");
        waiting::thread::up_to(Duration::from_secs(5), || !matches!(hub.try_wait(), Ok(None)));
        let _ = hub.kill();
        let _ = hub.wait();
    }

    pub(crate) fn client(&self) -> Connection {
        local_hub::connect_dialed(&self.paths, "test").unwrap()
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

impl Drop for Stack {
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
        .set("ROUNDHOUSE_CLAUDE_BIN", binaries().join("fake_claude"))
        .set("FAKE_CLAUDE_STATE", root.join("agent-state"))
        // So a test waits out only the time limits it's about. The hub passes the workers' on to them.
        .set(timers, short)
        // Only a test about a background watcher turns it on, so unrelated pollers don't race the test.
        .set(watchers, none)
        .set(worker_timers, worker_short)
        // So an agent started again doesn't sit through the CLI's 2 s before it asks after a task.
        .set("FAKE_CLAUDE_POLL_DEFAULT_MS", worker::Timers::FOR_TESTS.wait_poll.as_millis().to_string());
    environment
}
