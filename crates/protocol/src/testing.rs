//! What a test gives the daemon for tests, `tools/stand-ins/daemon-for-tests`, in its environment. Nothing in the
//! product reads them.

pub const ENV_TEST_HUB_TIMERS: &str = "ROUNDHOUSE_TEST_HUB_TIMERS";
pub const ENV_TEST_HUB_WATCHERS: &str = "ROUNDHOUSE_TEST_HUB_WATCHERS";
/// Cargo builds each test executable in its own directory. A test of installed copies leaves this unset.
pub const ENV_TEST_WORKER: &str = "ROUNDHOUSE_TEST_WORKER";
pub const ENV_TEST_WORKER_TIMERS: &str = "ROUNDHOUSE_TEST_WORKER_TIMERS";
/// Both GitHub's API and its device flow, such as a stand-in's address.
pub const ENV_TEST_GITHUB_API: &str = "ROUNDHOUSE_TEST_GITHUB_API";
/// The PID of the test a process was started for, which it stops with once it has gone, as
/// `process::testing::TestProcess` says.
pub const ENV_TEST_PROCESS: &str = "ROUNDHOUSE_TEST_PROCESS";
/// A tool the test hub leaves out to exercise an upgrade while an agent is running.
pub const ENV_TEST_OMIT_TOOL: &str = "ROUNDHOUSE_TEST_OMIT_TOOL";
/// The version the daemon says it is, as one from before an update would.
pub const ENV_TEST_BUILD: &str = "ROUNDHOUSE_TEST_BUILD";

/// The hub's endpoint for workers uses no relay and binds only to loopback, which keeps the test off the internet.
pub const ENV_TEST_NO_RELAYS: &str = "ROUNDHOUSE_TEST_NO_RELAYS";

/// The first port a test's hub's endpoints bind, which its run gives no other hub.
pub const ENV_TEST_ENDPOINT_PORTS: &str = "ROUNDHOUSE_TEST_ENDPOINT_PORTS";

/// Where the hub's browser reads which builds of Chrome there are, such as a listing the test serves, in place of
/// Google's.
pub const ENV_TEST_BROWSER_LISTING: &str = "ROUNDHOUSE_TEST_BROWSER_LISTING";

/// The program each chat's helper runs in a test's daemon, such as `computer-helper-standin`, given `ready`. Without
/// it, a chat's helper is a program that isn't there, so it fails to start rather than run the real one.
pub const ENV_TEST_COMPUTER_HELPER: &str = "ROUNDHOUSE_TEST_COMPUTER_HELPER";

/// Nothing in a workspace gets these.
pub const ENV_TEST: [&str; 12] = [
    ENV_TEST_WORKER,
    ENV_TEST_HUB_TIMERS,
    ENV_TEST_HUB_WATCHERS,
    ENV_TEST_WORKER_TIMERS,
    ENV_TEST_GITHUB_API,
    ENV_TEST_PROCESS,
    ENV_TEST_BUILD,
    ENV_TEST_OMIT_TOOL,
    ENV_TEST_NO_RELAYS,
    ENV_TEST_ENDPOINT_PORTS,
    ENV_TEST_BROWSER_LISTING,
    ENV_TEST_COMPUTER_HELPER,
];
