use std::path::PathBuf;
use std::pin::Pin;

pub struct Config {
    pub build: protocol::Build,
    /// A harness can supply a worker outside the hub's installation.
    pub worker: Option<PathBuf>,
    pub stops_with: Pin<Box<dyn Future<Output = ()> + Send>>,
    pub timers: hub::Timers,
    pub watchers: hub::Watchers,
    pub github: hub::GithubConfig,
    pub browser_builds: hub::BrowserBuilds,
    /// Used where `ROUNDHOUSE_RELAYS` names none.
    pub relays: hub::Relays,
    /// Bound where the hub's endpoints have no relays.
    pub endpoint_ports: hub::EndpointPorts,
}

impl Config {
    pub fn new(build: protocol::Build) -> Self {
        Self {
            build,
            worker: None,
            stops_with: Box::pin(std::future::pending()),
            timers: hub::Timers::DEFAULT,
            watchers: hub::Watchers::ALL,
            github: hub::GithubConfig::github(),
            browser_builds: hub::BrowserBuilds::googles(),
            relays: hub::Relays::Roundhouse,
            endpoint_ports: hub::EndpointPorts::PRODUCT,
        }
    }
}
