use std::pin::Pin;

/// The product's config is [`Config::new`]. A test's daemon is given another, which the rest of the daemon can't tell
/// from the product's.
pub struct Config {
    pub build: protocol::Build,
    pub hub_timers: hub::Timers,
    pub hub_watchers: hub::Watchers,
    pub worker_protocol: WorkerProtocol,
    pub worker_timers: worker::Timers,
    pub github: hub::GithubConfig,
    pub browser_builds: hub::BrowserBuilds,
    /// The program each chat's helper runs. `None` runs this one, in [`computer::HELPER_MODE`].
    pub computer_helper: Option<process::Program>,
    /// Used where `ROUNDHOUSE_RELAYS` names none.
    pub relays: hub::Relays,
    /// Bound where the hub's endpoints have no relays.
    pub endpoint_ports: hub::EndpointPorts,
    /// Besides being told to stop.
    pub stops_with: StopsWith,
    /// Besides the hub's variables, so nothing in a workspace gets them.
    pub also_forgotten: &'static [&'static str],
}

#[derive(Clone, Copy)]
pub enum WorkerProtocol {
    Current,
    #[cfg(any(test, feature = "testing"))]
    Seven,
}

pub type StopsWith = Pin<Box<dyn Future<Output = ()> + Send>>;

impl Config {
    pub fn new(build: protocol::Build) -> Self {
        Self {
            build,
            hub_timers: hub::Timers::DEFAULT,
            hub_watchers: hub::Watchers::ALL,
            worker_protocol: WorkerProtocol::Current,
            worker_timers: worker::Timers::DEFAULT,
            github: hub::GithubConfig::github(),
            browser_builds: hub::BrowserBuilds::googles(),
            computer_helper: None,
            relays: hub::Relays::Roundhouse,
            endpoint_ports: hub::EndpointPorts::PRODUCT,
            stops_with: Box::pin(std::future::pending()),
            also_forgotten: &[],
        }
    }
}
