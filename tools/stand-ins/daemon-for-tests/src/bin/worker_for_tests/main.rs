//! A worker with the timers and computer helper its test supplies.

mod misbehaving;

use std::process::ExitCode;

use process::testing::TestProcess;
use protocol::{Build, StampedBuild};
use worker_app::Config;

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
    worker_app::run(Config {
        build,
        worker_protocol: match var(protocol::testing::ENV_TEST_WORKER_PROTOCOL).as_deref() {
            None => worker_app::WorkerProtocol::Current,
            Some("7") => worker_app::WorkerProtocol::Seven,
            Some(other) => anyhow::bail!("unknown worker protocol {other}"),
        },
        worker_timers: worker::Timers::from_env(var),
        computer_helper: Some(computer_helper),
        stops_with: Box::pin(TestProcess::until_gone(TestProcess::from_env(var))),
        also_forgotten: &protocol::testing::ENV_TEST,
    })
}
