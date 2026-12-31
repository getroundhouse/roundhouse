//! The hub with its test's timers, endpoints and worker.

use std::process::ExitCode;

use daemon::Config;
use process::testing::TestProcess;
use protocol::{Build, StampedBuild};

fn main() -> anyhow::Result<ExitCode> {
    let var = |name: &str| std::env::var(name).ok();
    let build = var(protocol::testing::ENV_TEST_BUILD)
        .and_then(|version| StampedBuild::new(version.leak(), 1))
        .map_or(Build::UNSTAMPED, Build::from);
    if let Some(name) = var(protocol::testing::ENV_TEST_OMIT_TOOL) {
        hub::Hub::omit_tool_before_start(name);
    }
    daemon::run(Config {
        build,
        worker: std::env::var_os(protocol::testing::ENV_TEST_WORKER).map(Into::into),
        stops_with: Box::pin(TestProcess::until_gone(TestProcess::from_env(var))),
        timers: hub::Timers::from_env(var),
        watchers: hub::Watchers::from_env(var),
        github: hub::GithubConfig::from_env(var),
        browser_builds: hub::BrowserBuilds::from_env(var),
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
    })
}
