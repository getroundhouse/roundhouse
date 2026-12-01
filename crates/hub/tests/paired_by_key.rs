//! A device pairs with a hub by the code in its link and dials it by its key, through a relay, as
//! `docs/decisions/clients-dial-the-hub.md` says. The same list admits it as a client on the hub's machine, on both endpoints.

#![cfg(test)]

use std::time::Duration;

use client_core::Connection;
use client_endpoint::{ClientEndpoint, ClientKey, DialError, Dialed, PairedEndpoint, not_listed};
use dialing::Relays;
use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientFrame, ClientRequest, ClientResponse, ErrorCode, Hello, HubFrame, ReplyOutcome,
};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::pairing::{PairingCode, PairingLink};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};

const WITHIN: Duration = Duration::from_secs(10);

/// A hub running in this process, reached by its socket as the person who runs it is, with a relay of its own that a
/// device reaches it through.
struct Running {
    local: Connection,
    task: Option<std::thread::JoinHandle<()>>,
    url: String,
    paths: Paths,
    _relay: iroh_relay::server::Server,
    dir: tempfile::TempDir,
}

fn launch(url: &str, root: &std::path::Path, paths: &Paths) -> (std::thread::JoinHandle<()>, Connection) {
    let config = hub::HubConfig {
        build: protocol::Build::UNSTAMPED,
        network_address: ([127, 0, 0, 1], 0).into(),
        relays: Relays::Named(dialing::RelayUrls::parse(url).unwrap()),
        endpoint_ports: hub::EndpointPorts::PRODUCT,
        worker_exe: root.join("unused-worker"),
        paths: paths.clone(),
        shell: None,
        home: None,
        path: None,
        start: protocol::client::HubStart::ByHand,
        update_feed: None,
        agents: Vec::new(),
        timers: hub::Timers::DEFAULT,
        watchers: hub::Watchers::NONE,
        github: hub::GithubConfig::at("http://127.0.0.1:9".into()),
    };
    let task = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(hub::run(config, std::future::pending())).unwrap();
        runtime.shutdown_timeout(Duration::from_secs(1));
    });
    let socket = paths.socket.clone();
    let local = waiting::thread::until_ok(WITHIN, || {
        Connection::connect(&socket, "paired-test").map_err(|error| format!("hub did not start: {error}"))
    });
    (task, local)
}

impl Running {
    async fn start() -> Self {
        let mut config = iroh_relay::server::ServerConfig::default();
        config.relay = Some(iroh_relay::server::RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
        let relay = iroh_relay::server::Server::spawn(config).await.unwrap();
        let url = format!("http://{}", relay.http_addr().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let paths = protocol::paths::resolve(|name| match name {
            protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
            protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
            _ => None,
        })
        .unwrap();
        let (task, local) = launch(&url, dir.path(), &paths);
        Self { local, task: Some(task), url, paths, _relay: relay, dir }
    }

    /// Stops the hub by what its clients can ask of it, and starts the next on the same files, as an update does.
    fn restart(&mut self) {
        self.local.hub_shutdown().unwrap();
        self.task.take().unwrap().join().unwrap();
        let (task, local) = launch(&self.url, self.dir.path(), &self.paths);
        self.task = Some(task);
        self.local = local;
    }

    /// Waits for the hub to have stopped, as a client asked it to.
    fn stopped(&mut self) {
        self.task.take().unwrap().join().unwrap();
    }

    /// Where a device finds the hub, as its pairing link says.
    fn address(link: &PairingLink) -> HubAddress {
        HubAddress {
            key: link.hub_key.clone().expect("the hub gave its key"),
            relay: link.relay.clone(),
            direct: Vec::new(),
        }
    }

    fn list(&self) -> String {
        std::fs::read_to_string(&self.paths.authorized_clients).unwrap_or_default()
    }
}

struct Device {
    key: ClientKey,
    endpoint: PairedEndpoint,
}

impl Device {
    async fn of(link: &PairingLink) -> Self {
        let key = ClientKey::make();
        let endpoint = PairedEndpoint::bind(&key, &Running::address(link)).await.unwrap();
        Self { key, endpoint }
    }

    async fn pair(&self, code: &str, name: &str) -> Result<protocol::model::DeviceId, DialError> {
        let request = PairRequest { code: PairingCode::from(code), device_name: name.to_string() };
        self.endpoint.pair(&request).await.map(|paired| paired.device_id)
    }
}

struct Asking {
    dialed: Dialed,
    next: u64,
}

impl Asking {
    async fn hello(dialed: Dialed, device: Option<protocol::model::ClientDevice>) -> Self {
        let mut asking = Self { dialed, next: 1 };
        let hello = Hello {
            protocol_version: CLIENT_PROTOCOL_VERSION,
            client: "device".into(),
            oldest_protocol_version: None,
            device,
        };
        let reply = asking.ask(ClientRequest::Hello(hello)).await;
        assert!(matches!(reply, ReplyOutcome::Response(ClientResponse::Hello(_))), "{reply:?}");
        asking
    }

    async fn ask(&mut self, request: ClientRequest) -> ReplyOutcome {
        let id = self.next;
        self.next += 1;
        client_endpoint::write_frame(&mut self.dialed.send, &ClientFrame { id, request }).await.unwrap();
        loop {
            let frame: HubFrame = tokio::time::timeout(WITHIN, client_endpoint::read_frame(&mut self.dialed.recv))
                .await
                .expect("the hub answered")
                .unwrap();
            if let HubFrame::Reply { id: replied, outcome } = frame {
                assert_eq!(replied, id);
                return outcome;
            }
        }
    }
}

async fn dialed(device: &Device) -> Asking {
    Asking::hello(device.endpoint.dial().await.unwrap(), None).await
}

/// Whether the hub refused the dial in the handshake: the dial fails as [`DialError::NotListed`], or the connection closes
/// with the not-listed code before anything is answered. A client that took it for any other failure would retry for ever.
async fn refused(dialed: Result<Dialed, DialError>) -> bool {
    match dialed {
        Err(error) => matches!(error, DialError::NotListed),
        Ok(dialed) => {
            tokio::time::timeout(WITHIN, dialed.connection.closed()).await.is_ok_and(|closed| not_listed(&closed))
        }
    }
}

fn devices(reply: ReplyOutcome) -> Vec<protocol::pairing::Device> {
    let ReplyOutcome::Response(ClientResponse::Devices(devices)) = reply else { panic!("not the devices: {reply:?}") };
    devices.devices
}

/// The hub records the key the handshake proved, under the name it paired with, whatever the hello says.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_paired_is_listed_and_admitted_on_both_endpoints_by_the_key_it_proved() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;

    let paired = device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();
    let again = device.pair(pairing.code.as_str(), "Ada’s iPhone").await;

    assert_eq!(paired.as_str(), device.key.public());
    assert!(matches!(again, Err(DialError::Refused(_))), "a code pairs once: {again:?}");
    assert_eq!(running.local.pairing_wait(&pairing.code).unwrap().id, paired);
    assert!(
        running.list().lines().any(|line| line == format!("{} Ada’s iPhone", device.key.public())),
        "{}",
        running.list()
    );
    // Through the relay, where it pairs, and then on the loopback endpoint, which the same list admits.
    let claim = protocol::model::ClientDevice { id: "someone-else".into(), name: "Someone else".into() };
    let mut through_the_relay = Asking::hello(device.endpoint.dial().await.unwrap(), Some(claim)).await;
    let on_loopback = ClientEndpoint::bind(&device.key).await.unwrap();
    let address_file = running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    let mut on_the_hubs_machine = Asking::hello(on_loopback.dial(&address_file).await.unwrap(), None).await;
    let listed = devices(through_the_relay.ask(ClientRequest::DeviceList).await);
    let seen_from_loopback = devices(on_the_hubs_machine.ask(ClientRequest::DeviceList).await);

    let ours: Vec<_> = listed.iter().filter(|listed| listed.id == paired).collect();
    assert_eq!(ours.len(), 1, "{listed:?}");
    assert_eq!(ours[0].name, "Ada’s iPhone");
    assert_eq!(ours[0].connections, 2, "both connections are the one key's");
    assert!(listed.iter().all(|listed| listed.id.as_str() != "someone-else"), "{listed:?}");
    let ids =
        |devices: &[protocol::pairing::Device]| devices.iter().map(|device| device.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&seen_from_loopback), ids(&listed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_isnt_listed_is_refused_in_the_handshake_on_both_endpoints() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let stranger = Device::of(&pairing.link).await;

    let wrong = stranger.pair("not-the-code", "Mallory").await;
    let through_the_relay = stranger.endpoint.dial().await;
    let on_loopback = ClientEndpoint::bind(&stranger.key).await.unwrap();
    let on_the_hubs_machine = on_loopback.dial(&running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE)).await;

    assert!(matches!(wrong, Err(DialError::Refused(_))), "{wrong:?}");
    assert!(!running.list().contains(&stranger.key.public()), "{}", running.list());
    // Refused as the connection is made, so the dial itself fails, and no stream was opened to say anything on.
    assert!(refused(through_the_relay).await, "the relay endpoint admitted an unlisted key");
    assert!(refused(on_the_hubs_machine).await, "the loopback endpoint admitted an unlisted key");
}

/// A device is the hub's user: it can stop the hub, which the socket's client can, and a token's connection can't.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_can_stop_the_hub_and_manage_devices() {
    let mut running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();
    let mut asking = dialed(&device).await;

    let next = asking.ask(ClientRequest::PairingStart).await;
    let status = asking.ask(ClientRequest::HubStatus).await;
    let shutdown = asking.ask(ClientRequest::HubShutdown).await;

    assert!(matches!(next, ReplyOutcome::Response(ClientResponse::Pairing(_))), "{next:?}");
    assert!(matches!(status, ReplyOutcome::Response(ClientResponse::HubStatus(_))), "{status:?}");
    assert!(matches!(shutdown, ReplyOutcome::Response(_)), "{shutdown:?}");
    running.stopped();
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_device_closes_its_live_connection_at_once() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();
    let mut asking = dialed(&device).await;
    assert!(matches!(asking.ask(ClientRequest::HubStatus).await, ReplyOutcome::Response(_)));

    running.local.device_revoke(&id).unwrap();

    let closed = tokio::time::timeout(Duration::from_secs(3), asking.dialed.connection.closed()).await;
    assert!(closed.is_ok(), "the connection stayed open after the device was revoked");
    assert!(!running.list().contains(&device.key.public()), "{}", running.list());
    assert!(running.local.device_list().unwrap().iter().all(|listed| listed.id != id));
    assert!(refused(device.endpoint.dial().await).await, "a revoked key was admitted");
}

/// A client on the hub's machine that listed itself is admitted, but isn't a device that paired.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_list_holds_only_those_that_paired() {
    let running = Running::start().await;
    let own = ClientKey::make();
    dialing::client_list::add(&running.paths.authorized_clients, &own.public(), "desktop").unwrap();
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();

    let listed = running.local.device_list().unwrap();

    assert_eq!(listed.iter().map(|listed| &listed.id).collect::<Vec<_>>(), [&id], "{listed:?}");
    assert!(running.list().contains(&own.public()), "{}", running.list());
}

/// What lists a device, and the hub's reaching its relay for it, outlast the hub, so an update doesn't have it pair again.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_paired_is_admitted_again_by_the_hub_that_follows() {
    let mut running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();

    running.restart();

    let mut asking = dialed(&device).await;
    assert!(matches!(asking.ask(ClientRequest::HubStatus).await, ReplyOutcome::Response(_)));
    let listed = running.local.device_list().unwrap();
    assert!(listed.iter().any(|listed| listed.id == id && listed.name == "Ada’s iPhone"), "{listed:?}");
}

/// A device through the relay is the key it proved, whatever its hello says; a client on the hub's machine is the one that
/// says it.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_a_request_is_from_is_the_key_through_the_relay_and_the_hello_on_the_hubs_machine() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();
    let start = || {
        ClientRequest::SessionConversationStart(protocol::client::conversation::SessionConversationStart {
            id: "no-such-chat".into(),
        })
    };
    let code_of = |reply: ReplyOutcome| match reply {
        ReplyOutcome::Error(error) => error.code,
        ReplyOutcome::Response(response) => panic!("a chat that isn't there answered: {response:?}"),
    };
    let claim = protocol::model::ClientDevice { id: "someone-else".into(), name: "Someone else".into() };
    let mut saying_nothing = Asking::hello(device.endpoint.dial().await.unwrap(), None).await;
    let mut saying_another = Asking::hello(device.endpoint.dial().await.unwrap(), Some(claim)).await;
    let on_loopback = ClientEndpoint::bind(&device.key).await.unwrap();
    let address_file = running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    let mut on_the_hubs_machine = Asking::hello(on_loopback.dial(&address_file).await.unwrap(), None).await;

    let through_the_relay = code_of(saying_nothing.ask(start()).await);
    let claiming = code_of(saying_another.ask(start()).await);
    let from_loopback = code_of(on_the_hubs_machine.ask(start()).await);

    assert_eq!(through_the_relay, ErrorCode::NotFound);
    assert_eq!(claiming, ErrorCode::NotFound);
    assert_eq!(from_loopback, ErrorCode::InvalidRequest, "a client on the hub's machine says which device it's on");
}
