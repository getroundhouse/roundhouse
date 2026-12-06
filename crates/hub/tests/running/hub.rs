//! A hub that runs in the test's process, with its own relay or another's.

use std::time::Duration;

use client_core::Connection;
use dialing::Relays;
use protocol::dialing::HubAddress;
use protocol::pairing::PairingLink;
use protocol::paths::Paths;

pub(crate) const WITHIN: Duration = Duration::from_secs(10);

/// A hub running in this process, reached by its loopback endpoint, with a relay that a device reaches it through: its own relay,
/// or, for one started [`Running::beside`] another, that hub's.
pub(crate) struct Running {
    pub(crate) local: Connection,
    pub(crate) task: Option<std::thread::JoinHandle<()>>,
    pub(crate) url: String,
    pub(crate) paths: Paths,
    pub(crate) _relay: Option<iroh_relay::server::Server>,
    pub(crate) dir: tempfile::TempDir,
    timers: hub::Timers,
}

/// So the tests' connections on the hub's machine use a key apart from the command line's.
fn keep_this_processs_client_key_apart() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        // Left, as the process ends with its tests.
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    });
}

fn launch(
    url: &str,
    root: &std::path::Path,
    paths: &Paths,
    timers: hub::Timers,
) -> (std::thread::JoinHandle<()>, Connection) {
    let config = hub::HubConfig {
        build: protocol::Build::UNSTAMPED,
        relays: Relays::Named(dialing::RelayUrls::parse(url).unwrap()),
        endpoint_ports: hub::EndpointPorts::PRODUCT,
        worker_exe: root.join("unused-worker"),
        paths: paths.clone(),
        shell: None,
        home: None,
        path: None,
        start: protocol::client::HubStart::ByHand,
        update_feed: None,
        released_hubs: hub::ReleasedHubs::published(),
        agents: Vec::new(),
        timers,
        watchers: hub::Watchers::NONE,
        github: hub::GithubConfig::at("http://127.0.0.1:9".into()),
    };
    let task = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(hub::run(config, std::future::pending())).unwrap();
        runtime.shutdown_timeout(Duration::from_secs(1));
    });
    keep_this_processs_client_key_apart();
    let local = waiting::thread::until_ok(WITHIN, || {
        local_hub::connect_local(paths, "paired-test").map_err(|error| format!("hub did not start: {error}"))
    });
    (task, local)
}

impl Running {
    pub(crate) async fn start() -> Self {
        Self::start_timed(hub::Timers::DEFAULT).await
    }

    /// A hub that runs with `timers`, on its own relay.
    pub(crate) async fn start_timed(timers: hub::Timers) -> Self {
        let mut config = iroh_relay::server::ServerConfig::default();
        config.relay = Some(iroh_relay::server::RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
        let relay = iroh_relay::server::Server::spawn(config).await.unwrap();
        let url = format!("http://{}", relay.http_addr().unwrap());
        Self::on(url, Some(relay), timers)
    }

    /// Another hub on this one's relay, which stays as long as this one does.
    pub(crate) fn beside(&self) -> Self {
        Self::on(self.url.clone(), None, hub::Timers::DEFAULT)
    }

    fn on(url: String, relay: Option<iroh_relay::server::Server>, timers: hub::Timers) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = protocol::paths::resolve(|name| match name {
            protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
            protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
            _ => None,
        })
        .unwrap();
        let (task, local) = launch(&url, dir.path(), &paths, timers);
        Self { local, task: Some(task), url, paths, _relay: relay, dir, timers }
    }

    /// Stops the hub by what its clients can ask of it, and starts the next on the same files, as an update does.
    pub(crate) fn restart(&mut self) {
        self.local.hub_shutdown().unwrap();
        self.task.take().unwrap().join().unwrap();
        let (task, local) = launch(&self.url, self.dir.path(), &self.paths, self.timers);
        self.task = Some(task);
        self.local = local;
    }

    /// Waits for the hub to have stopped, as a client asked it to.
    pub(crate) fn stopped(&mut self) {
        self.task.take().unwrap().join().unwrap();
    }

    /// Where a device finds the hub, as its pairing link says.
    pub(crate) fn address(link: &PairingLink) -> HubAddress {
        HubAddress { key: link.hub_key.clone(), relay: link.relay.clone(), direct: Vec::new() }
    }

    pub(crate) fn list(&self) -> String {
        std::fs::read_to_string(&self.paths.authorized_clients).unwrap_or_default()
    }
}
