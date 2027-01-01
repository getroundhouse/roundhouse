//! A worker with the timers and computer helper its test supplies.

mod misbehaving;

use std::process::ExitCode;

use process::testing::TestProcess;
use protocol::{Build, StampedBuild, testing};
use worker_app::Config;

fn main() -> anyhow::Result<ExitCode> {
    if misbehaving::run_if_asked()? {
        return Ok(ExitCode::SUCCESS);
    }
    let var = |name: &str| std::env::var(name).ok();
    let build = var(testing::ENV_TEST_BUILD)
        .and_then(|version| StampedBuild::new(version.leak(), 1))
        .map_or(Build::UNSTAMPED, Build::from);
    // Never the real helper, which would show a display on the screen of whoever runs the tests. A test that uses apps
    // names the stand-in, and in any other a chat's helper is a program that isn't there, so it fails to start.
    let computer_helper = match var(testing::ENV_TEST_COMPUTER_HELPER) {
        Some(program) => process::Program::new(program, ["ready"]),
        None => process::Program::new("no-computer-helper-in-tests", std::iter::empty::<&str>()),
    };
    worker_app::run(Config {
        build,
        worker_timers: worker::Timers::from_env(var),
        computer_helper: Some(computer_helper),
        stops_with: Box::pin(TestProcess::until_gone(TestProcess::from_env(var))),
        also_forgotten: &[
            testing::ENV_TEST_WORKER,
            testing::ENV_TEST_HUB_TIMERS,
            testing::ENV_TEST_HUB_WATCHERS,
            testing::ENV_TEST_WORKER_TIMERS,
            testing::ENV_TEST_GITHUB_API,
            process::testing::ENV_TEST_PROCESS,
            testing::ENV_TEST_BUILD,
            testing::ENV_TEST_OMIT_TOOL,
            testing::ENV_TEST_NO_RELAYS,
            testing::ENV_TEST_ENDPOINT_PORTS,
            testing::ENV_TEST_BROWSER_LISTING,
            testing::ENV_TEST_COMPUTER_HELPER,
        ],
    })
}
