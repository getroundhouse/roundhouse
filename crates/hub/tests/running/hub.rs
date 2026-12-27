//! A hub that runs in the test's process, with its own relay or another's.

use std::time::Duration;

use client_core::Connection;
use hub_endpoint::Relays;
use protocol::dialing::HubAddress;
use protocol::pairing::PairingLink;
use protocol::paths::Paths;

pub(crate) const WITHIN: Duration = waiting::LIMIT;

/// A hub running in this process, reached by its loopback endpoint, with a relay that a device reaches it through: its
/// own relay, or, for one started [`Running::beside`] another, that hub's.
pub(crate) struct Running {
    pub(crate) local: Connection,
    pub(crate) task: Option<std::thread::JoinHandle<()>>,
    pub(crate) url: String,
    pub(crate) paths: Paths,
    pub(crate) _relay: Option<iroh_relay::server::Server>,
    pub(crate) dir: tempfile::TempDir,
    // Reuses the test's multi-threaded Tokio runtime so dropping `Running` inside an async test does not block.
    pub(crate) runtime: tokio::runtime::Handle,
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
    runtime: &tokio::runtime::Handle,
    url: &str,
    root: &std::path::Path,
    paths: &Paths,
) -> (std::thread::JoinHandle<()>, Connection) {
    let config = hub::HubConfig {
        metrics: None,
        build: protocol::Build::UNSTAMPED,
        relays: Relays::Named(hub_endpoint::RelayUrls::parse(url).unwrap()),
        endpoint_ports: hub::EndpointPorts::PRODUCT,
        worker_exe: root.join("unused-worker"),
        paths: paths.clone(),
        shell: None,
        home: None,
        path: None,
        start: protocol::client::HubStart::ByHand,
        mac_start: None,
        update_feed: None,
        released_hubs: hub::ReleasedHubs::published(),
        agents: Vec::new(),
        timers: hub::Timers::DEFAULT,
        watchers: hub::Watchers::NONE,
        github: hub::GithubConfig::at("http://127.0.0.1:9".into()),
        browser_builds: hub::BrowserBuilds::from_env(|_| None),
    };
    let task = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(hub::run(config, std::future::pending())).unwrap();
        runtime.shutdown_timeout(Duration::from_secs(1));
    });
    keep_this_processs_client_key_apart();
    let local = waiting::thread::until_ok(WITHIN, || {
        local_hub::connect_local(runtime, paths, "paired-test").map_err(|error| format!("hub did not start: {error}"))
    });
    (task, local)
}

impl Running {
    pub(crate) async fn start() -> Self {
        let mut config = iroh_relay::server::ServerConfig::default();
        config.relay = Some(iroh_relay::server::RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
        let relay = iroh_relay::server::Server::spawn(config).await.unwrap();
        let url = format!("http://{}", relay.http_addr().unwrap());
        Self::on(url, Some(relay))
    }

    /// Another hub on this one's relay, which stays as long as this one does.
    pub(crate) fn beside(&self) -> Self {
        Self::on(self.url.clone(), None)
    }

    fn on(url: String, relay: Option<iroh_relay::server::Server>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = protocol::paths::resolve(|name| match name {
            protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
            protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
            _ => None,
        })
        .unwrap();
        let runtime = tokio::runtime::Handle::current();
        let (task, local) = launch(&runtime, &url, dir.path(), &paths);
        Self { local, task: Some(task), url, paths, _relay: relay, dir, runtime }
    }

    /// This hub's worker executable is a stand-in path. Give it a project for tests of the client connection.
    pub(crate) fn seed_project(&self, path: &std::path::Path) -> protocol::model::Project {
        process::testing::repository_with_a_commit(path);
        let store = hub::store::Store::open(&self.paths.database, &self.paths.backups_dir).unwrap();
        store.add_project(&"p".into(), &"r".into(), "Checkout", path.to_str().unwrap(), 0).unwrap()
    }

    /// Stops the hub by what its clients can ask of it, and starts the next on the same files, as an update does.
    pub(crate) fn restart(&mut self) {
        self.local.hub_shutdown().unwrap();
        self.stopped();
        self.start_again();
    }

    pub(crate) fn start_again(&mut self) {
        let (task, local) = launch(&self.runtime, &self.url, self.dir.path(), &self.paths);
        self.task = Some(task);
        self.local = local;
    }

    /// Waits for the hub to have stopped, as a client asked it to.
    pub(crate) fn stopped(&mut self) {
        let task = self.task.take().unwrap();
        waiting::thread::until(WITHIN, "the hub never stopped", || task.is_finished());
        task.join().unwrap();
    }

    /// Where a device finds the hub, as its pairing link says.
    pub(crate) fn address(link: &PairingLink) -> HubAddress {
        HubAddress { key: link.hub_key.clone(), relay: link.relay.clone(), direct: Vec::new() }
    }

    pub(crate) fn list(&self) -> String {
        std::fs::read_to_string(&self.paths.authorized_clients).unwrap_or_default()
    }
}
