use std::path::Path;

use process::testing::WholeEnvironment;

pub(crate) fn daemon_for_tests() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_daemon_for_tests"))
}

pub(crate) fn stand_in_hub() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_STAND_IN_HUB_stand_in_hub"))
}

/// The hub's environment, with its own home, so a real settings file or `gh` login can't change what these tests
/// do, and the timers that only make a test wait shortened.
pub(crate) fn hub_environment() -> WholeEnvironment {
    // Under Cargo's target directory, so runs can't pile up in the system's temporary directory.
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (timers, short) = hub::Timers::FOR_TESTS.env();
    // Enable proactive model discovery so the new-workspace dialog gets Claude's catalog from `fake_claude`.
    let (watchers, catalogs) = hub::Watchers { model_catalog: true, ..hub::Watchers::NONE }.env();
    let (worker_timers, worker_short) = worker::Timers::FOR_TESTS.env();
    let mut environment = WholeEnvironment::for_a_test(&scratch.join("ui-home"));
    environment
        // A test that has `gh` answer puts its own ahead of this one.
        .put_first_on_path(process::testing::logged_out_gh())
        .set("ROUNDHOUSE_CLAUDE_BIN", env!("CARGO_BIN_FILE_FAKE_CLAUDE_fake_claude"))
        // Tests that don't configure Codex or Antigravity shouldn't download managed CLIs from the internet.
        .set(protocol::paths::ENV_CODEX_BIN, scratch.join("no-codex"))
        .set(protocol::paths::ENV_ANTIGRAVITY_BIN, scratch.join("no-antigravity"))
        .set(protocol::testing::ENV_TEST_WORKER, env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_worker_for_tests"))
        // So a hub reaches no relay, which keeps a test off the internet.
        .set(protocol::testing::ENV_TEST_NO_RELAYS, "1")
        // So a test waits out only the time limits it's about. The hub passes the workers' on to them.
        .set(timers, short)
        // So unrelated pollers don't race the test.
        .set(watchers, catalogs)
        .set(worker_timers, worker_short)
        .set("FAKE_CLAUDE_STATE", scratch.join("ui-agent-state"))
        // So an agent started again doesn't sit through the CLI's 2 s before it asks after a task.
        .set("FAKE_CLAUDE_POLL_DEFAULT_MS", hub::Timers::FOR_TESTS.wait_poll.as_millis().to_string());
    environment
}
