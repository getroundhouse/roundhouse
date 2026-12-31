//! A hub whose database is from an earlier version, reached as it starts.

use std::path::Path;

use client_core::{ClientError, Connection, Introduction};
use client_dial::PairedHub;
use client_endpoint::{ClientKey, Route};
use connection_iroh::TestRelay;
use hub_endpoint::{HubEndpoint, LOOPBACK_PORTS, RelayUrls, Relays, client_list};
use protocol::client::startup::{Startup, StartupFailure};
use protocol::paths::{ENV_HOME, ENV_WORKSPACES, Paths, WORKER_ENDPOINT_FILE};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::{JoinHandle, spawn_blocking};
use waiting::task::for_signal;

use super::{HubConfig, run};
use crate::store::{BEFORE_AUTO_UPDATE, migrate_to, open_connection};

fn paths_in(dir: &Path) -> Paths {
    let paths = protocol::paths::resolve(|name| match name {
        ENV_HOME => Some(dir.join("data").display().to_string()),
        ENV_WORKSPACES => Some(dir.join("workspaces").display().to_string()),
        _ => None,
    })
    .unwrap();
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    paths
}

fn config(paths: &Paths, relay: &TestRelay) -> HubConfig {
    HubConfig {
        metrics: None,
        build: protocol::Build::UNSTAMPED,
        relays: Relays::Named(RelayUrls::parse(relay.url()).unwrap()),
        endpoint_ports: crate::EndpointPorts::PRODUCT,
        worker_exe: paths.data_dir.join("unused-worker"),
        paths: paths.clone(),
        shell: None,
        home: None,
        path: None,
        start: protocol::client::HubStart::ByHand,
        mac_start: None,
        update_feed: None,
        released_hubs: crate::ReleasedHubs::published(),
        agents: Vec::new(),
        timers: crate::Timers::DEFAULT,
        watchers: crate::Watchers::NONE,
        github: github::GithubConfig::at("http://127.0.0.1:9".into()),
        browser_builds: crate::BrowserBuilds::from_env(|_| None),
    }
}

struct Waiting {
    connecting: JoinHandle<client_core::Result<Connection>>,
    heard: UnboundedReceiver<Startup>,
}

impl Waiting {
    fn on(connect: impl FnOnce(&Handle, Introduction) -> client_core::Result<Connection> + Send + 'static) -> Self {
        let (steps, heard) = unbounded_channel();
        let introduction =
            Introduction::on("desktop", "desktop").hearing_start(move |step| drop(steps.send(step.clone())));
        let runtime = Handle::current();
        Self { connecting: spawn_blocking(move || connect(&runtime, introduction)), heard }
    }

    async fn hears(&mut self, wanted: &Startup) {
        for_signal("the hub to say how its start goes", async {
            while self.heard.recv().await.expect("a step") != *wanted {}
        })
        .await;
    }
}

/// The app that started the hub and a device that's away from it both dial while the update has the database.
#[tokio::test(flavor = "multi_thread")]
async fn clients_here_and_away_hear_an_update_and_are_then_served_on_the_connection_they_waited_on() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    let relay = TestRelay::start().await.unwrap();
    let config = config(&paths, &relay);

    // The last hub paired a phone and left an older database.
    let phone = ClientKey::make();
    client_list::add(&paths.authorized_clients, &phone.public(), "phone").unwrap();
    let mut last = open_connection(&paths.database).unwrap();
    migrate_to(&mut last, None, BEFORE_AUTO_UPDATE).unwrap();
    last.execute("INSERT INTO paired_devices VALUES (?, 0, 0)", [phone.public()]).unwrap();
    let key_file = paths.data_dir.join(WORKER_ENDPOINT_FILE);
    let last_endpoint = HubEndpoint::bind(&key_file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let hub_key = last_endpoint.address().await.unwrap().key.into();
    last_endpoint.close().await;

    // The update's first write waits for this one, for as long as `busy_timeout` says.
    last.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (stop, stops) = tokio::sync::oneshot::channel::<()>();
    let hub = tokio::spawn(run(config, Box::pin(async move { drop(stops.await) })));
    let paired = PairedHub { hub_name: "Studio".into(), hub_key, relay: Some(relay.url().into()), direct: Vec::new() };
    let mut waiting = [
        Waiting::on(move |runtime, introduction| {
            let dial = || local_hub::connect_local(runtime, &paths, introduction.clone());
            Ok(waiting::thread::until_ok(waiting::LIMIT, dial))
        }),
        Waiting::on(move |runtime, introduction| {
            client_dial::connect_as(runtime, &paired, &phone, Route::Any, introduction)
        }),
    ];
    for client in &mut waiting {
        client.hears(&Startup::UpdatingDatabase { percent: 0 }).await;
    }
    last.execute_batch("ROLLBACK").unwrap();

    for mut client in waiting {
        client.hears(&Startup::Ready).await;
        let connection = for_signal("the hub to serve it", client.connecting).await.unwrap().unwrap();
        connection.hub_status().unwrap();
    }
    stop.send(()).unwrap();
    for_signal("the hub to stop", hub).await.unwrap().unwrap();
}

/// The migration can take the last of the disk, so what's written after it is what fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_why_a_hub_couldnt_start_once_its_database_was_open() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths_in(dir.path());
    local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    let relay = TestRelay::start().await.unwrap();
    let config = config(&paths, &relay);
    crate::store::Store::open(&paths.database, &paths.backups_dir).unwrap();
    let no_room = "CREATE TRIGGER full BEFORE INSERT ON local_storage BEGIN SELECT RAISE(ABORT, 'no room'); END";
    open_connection(&paths.database).unwrap().execute_batch(no_room).unwrap();

    let hub = tokio::spawn(run(config, Box::pin(std::future::pending())));
    let mut app = Waiting::on(move |runtime, introduction| {
        waiting::thread::until_ok(waiting::LIMIT, || {
            match local_hub::connect_local(runtime, &paths, introduction.clone()) {
                Err(ClientError::DidntStart(why)) => Ok(Err(ClientError::DidntStart(why))),
                connected => connected.map(Ok),
            }
        })
    });

    let refused = for_signal("the app to be told", &mut app.connecting).await.unwrap().err().unwrap();
    assert!(
        matches!(&refused, ClientError::DidntStart(StartupFailure::Other(why)) if why.contains("no room")),
        "{refused:?}"
    );
    hub.abort();
}
