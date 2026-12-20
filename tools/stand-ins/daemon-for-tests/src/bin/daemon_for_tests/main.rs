//! The daemon, with another `main` that gives it what a test says in its environment: timers, where GitHub is, where
//! the hub's browser reads its builds, the program each chat's helper runs, the build it is, and the test to stop with.
//! A test can also ask a particular instance's worker to misbehave once it dials.

mod misbehaving;

use std::process::ExitCode;

use daemon::Config;
use process::testing::TestProcess;
use protocol::{Build, StampedBuild};

fn main() -> anyhow::Result<ExitCode> {
    if misbehaving::run_if_asked()? {
        return Ok(ExitCode::SUCCESS);
    }
    let var = |name: &str| std::env::var(name).ok();
    let build = var(protocol::testing::ENV_TEST_BUILD)
        .and_then(|version| StampedBuild::new(version.leak(), 1))
        .map_or(Build::UNSTAMPED, Build::from);
    // Never the real helper, which would show a display on the screen of whoever runs the tests. A test that uses apps
    // names the stand-in, and in any other a chat's helper is a program that isn't there, so it fails to start.
    let computer_helper = match var(protocol::testing::ENV_TEST_COMPUTER_HELPER) {
        Some(program) => process::Program::new(program, ["ready"]),
        None => process::Program::new("no-computer-helper-in-tests", std::iter::empty::<&str>()),
    };
    daemon::run(Config {
        hub_timers: hub::Timers::from_env(var),
        hub_watchers: hub::Watchers::from_env(var),
        worker_protocol: match var(protocol::testing::ENV_TEST_WORKER_PROTOCOL).as_deref() {
            None => daemon::WorkerProtocol::Current,
            Some("7") => daemon::WorkerProtocol::Seven,
            Some(other) => anyhow::bail!("unknown worker protocol {other}"),
        },
        worker_timers: worker::Timers::from_env(var),
        github: hub::GithubConfig::from_env(var),
        browser_builds: hub::BrowserBuilds::from_env(var),
        computer_helper: Some(computer_helper),
        endpoint_ports: match var(protocol::testing::ENV_TEST_ENDPOINT_PORTS) {
            Some(first) => first
                .parse()
                .ok()
                .and_then(hub::EndpointPorts::for_a_test)
                .ok_or_else(|| anyhow::anyhow!("{first} isn't the first of a test hub's ports"))?,
            None => hub::EndpointPorts::PRODUCT,
        },
        relays: if var(protocol::testing::ENV_TEST_NO_RELAYS).is_some() {
            hub::Relays::None
        } else {
            hub::Relays::Roundhouse
        },
        stops_with: Box::pin(TestProcess::until_gone(TestProcess::from_env(var))),
        also_forgotten: &protocol::testing::ENV_TEST,
        ..Config::new(build)
    })
}
