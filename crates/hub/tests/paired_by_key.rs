//! A device pairs with a hub by the code in its link and dials it by its key, through a relay, as
//! `docs/decisions/clients-dial-the-hub.md` says. The same list admits it as a client on the hub's machine, on both endpoints.

#![cfg(test)]

mod running;

use std::time::Duration;

use client_core::Connection;
use client_endpoint::{ClientEndpoint, ClientKey, DialError, Dialed, PairedEndpoint, Route, not_listed};
use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientFrame, ClientRequest, ClientResponse, ErrorCode, Hello, HubFrame, ReplyOutcome,
};
use protocol::dialing::{HubAddress, PairRequest};
use protocol::pairing::{PairingCode, PairingLink};
use protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE;

use running::{Running, WITHIN};

struct Device {
    key: ClientKey,
    endpoint: PairedEndpoint,
    hub: HubAddress,
}

impl Device {
    async fn of(link: &PairingLink) -> Self {
        let (key, hub) = (ClientKey::make(), Running::address(link));
        let endpoint = PairedEndpoint::of(&key, Route::Any, &hub).await.unwrap();
        Self { key, endpoint, hub }
    }

    async fn pair(&self, code: &str, name: &str) -> Result<protocol::model::DeviceId, DialError> {
        let request = PairRequest { code: PairingCode::from(code), device_name: name.to_string() };
        self.endpoint.pair(&self.hub, &request).await.map(|paired| paired.device_id)
    }

    async fn dial(&self) -> Result<Dialed, DialError> {
        self.endpoint.dial(&self.hub).await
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
    Asking::hello(device.dial().await.unwrap(), None).await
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
#[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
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
    let mut through_the_relay = Asking::hello(device.dial().await.unwrap(), Some(claim)).await;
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

/// It would otherwise hold its place among the few that may be pairing at once for as long as it stayed connected. The
/// code it was given still works.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_never_says_its_code_is_let_go_of_once_its_time_to_pair_is_up() {
    let timers = hub::Timers { pair_within: Duration::from_millis(200), ..hub::Timers::DEFAULT };
    let running = Running::start_timed(timers).await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let silent = device.endpoint.connect_to_pair(&device.hub).await.unwrap();

    let closed = tokio::time::timeout(Duration::from_secs(5), silent.closed()).await;

    assert!(closed.is_ok(), "the hub kept a connection that said nothing");
    assert!(device.pair(pairing.code.as_str(), "Ada’s iPhone").await.is_ok(), "the code still works");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_isnt_listed_is_refused_in_the_handshake_on_both_endpoints() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let stranger = Device::of(&pairing.link).await;

    let wrong = stranger.pair("not-the-code", "Mallory").await;
    let through_the_relay = stranger.dial().await;
    let on_loopback = ClientEndpoint::bind(&stranger.key).await.unwrap();
    let on_the_hubs_machine = on_loopback.dial(&running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE)).await;

    assert!(matches!(wrong, Err(DialError::Refused(_))), "{wrong:?}");
    assert!(!running.list().contains(&stranger.key.public()), "{}", running.list());
    // Refused as the connection is made, so the dial itself fails, and no stream was opened to say anything on.
    assert!(refused(through_the_relay).await, "the relay endpoint admitted an unlisted key");
    assert!(refused(on_the_hubs_machine).await, "the loopback endpoint admitted an unlisted key");
}

#[spec_link::spec("hubs.md", "pairing-a-device-trusts-it-with-the-hub-s-machine")]
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_can_change_the_hubs_settings_manage_devices_and_stop_the_hub() {
    let mut running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.code.as_str(), "Ada’s iPhone").await.unwrap();
    let other_pairing = running.local.pairing_start().unwrap();
    let other = Device::of(&other_pairing.link).await;
    let other_id = other.pair(other_pairing.code.as_str(), "Ada’s iPad").await.unwrap();
    let mut asking = dialed(&device).await;
    let settings = protocol::model::HubSettingsChange { keep_awake: Some(false), ..Default::default() };

    let next = asking.ask(ClientRequest::PairingStart).await;
    let configured = asking.ask(ClientRequest::HubConfigure(protocol::client::admin::HubConfigure { settings })).await;
    let revoked =
        asking.ask(ClientRequest::DeviceRevoke(protocol::client::devices::DeviceRevoke { id: other_id })).await;
    let status = asking.ask(ClientRequest::HubStatus).await;
    let shutdown = asking.ask(ClientRequest::HubShutdown).await;

    assert!(matches!(next, ReplyOutcome::Response(ClientResponse::Pairing(_))), "{next:?}");
    assert!(matches!(configured, ReplyOutcome::Response(ClientResponse::HubSettings(_))), "{configured:?}");
    assert!(matches!(revoked, ReplyOutcome::Response(_)), "{revoked:?}");
    assert!(!running.list().contains(&other.key.public()), "{}", running.list());
    assert!(matches!(status, ReplyOutcome::Response(ClientResponse::HubStatus(_))), "{status:?}");
    assert!(matches!(shutdown, ReplyOutcome::Response(_)), "{shutdown:?}");
    running.stopped();
}

#[spec_link::spec("hubs.md", "on-the-hub-s-machine-you-can-list-the-paired-devices-and-revoke-any-of-them")]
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
    assert!(refused(device.dial().await).await, "a revoked key was admitted");
}

/// A client on the hub's machine that listed itself is admitted, but isn't a device that paired.
#[spec_link::spec("hubs.md", "on-the-hub-s-machine-you-can-list-the-paired-devices-and-revoke-any-of-them")]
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
    let mut saying_nothing = Asking::hello(device.dial().await.unwrap(), None).await;
    let mut saying_another = Asking::hello(device.dial().await.unwrap(), Some(claim)).await;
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

/// Connects as a paired device, as an app does, with what pairing gave it.
struct Paired {
    hub: client_dial::PairedHub,
    key: ClientKey,
}

impl client_core::link::Connect for Paired {
    type With = ();
    type Failure = String;

    fn connect(&mut self) -> Result<(Connection, ()), client_core::link::Refused<String>> {
        client_dial::connect(&self.hub, &self.key, Route::Any, "test")
            .map(|client| (client, ()))
            .map_err(|e| client_core::link::Refused::by(&e, e.to_string()))
    }

    fn lost(&self, lost: &client_core::link::Lost) -> String {
        lost.to_string()
    }
}

/// What's typed while the device is revoked is kept once it pairs again, which leaves its key as it was.
#[spec_link::spec("hubs.md", "on-the-hub-s-machine-you-can-list-the-paired-devices-and-revoke-any-of-them")]
#[spec_link::spec(
    "hubs/connecting.md",
    "when-only-a-person-can-fix-what-stops-the-connection-the-app-says-what-to-do-and-waits-for-them"
)]
#[tokio::test(flavor = "multi_thread")]
async fn drafts_typed_while_a_device_is_revoked_are_kept_once_it_pairs_again() {
    use client_core::link::{Link, LinkState, Waits};
    use client_core::{DraftChange, DraftKey};
    use protocol::model::NewWorkspaceDraftToKeep;

    let running = Running::start().await;
    let key = ClientKey::make();
    let pair = |link: PairingLink, key: ClientKey| {
        tokio::task::spawn_blocking(move || client_dial::pair(&link, &key, Route::Any, "Desktop").unwrap())
    };
    let first = pair(running.local.pairing_start().unwrap().link, key.clone()).await.unwrap();
    let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));
    let link = Link::start_waiting(Paired { hub: first.clone(), key: key.clone() }, waits);
    let hub = link.hub();
    waiting::thread::until(WITHIN, "never caught up", || hub.caught_up());
    let drafts = hub.drafts();

    running.local.device_revoke(&protocol::model::DeviceId::from(key.public())).unwrap();
    waiting::thread::until(WITHIN, "the link to stop for a person", || matches!(link.state(), LinkState::Stopped(_)));
    drafts.set(DraftChange::NewWorkspace(NewWorkspaceDraftToKeep {
        text: "Kept across re-pairing".into(),
        ..Default::default()
    }));
    waiting::thread::until(WITHIN, "the draft to be waiting for a hub", || drafts.unkept(&DraftKey::NewWorkspace));

    let second = pair(running.local.pairing_start().unwrap().link, key.clone()).await.unwrap();
    assert_eq!(first, second, "the same hub, the same device");
    link.connect_with(Paired { hub: second, key });
    waiting::thread::until(WITHIN, "never caught up again", || hub.caught_up());
    waiting::thread::until(WITHIN, "the draft to be kept", || !drafts.unkept(&DraftKey::NewWorkspace));
    assert_eq!(running.local.records().unwrap().new_workspace_draft.unwrap().text, "Kept across re-pairing");
}

// A device connected to several hubs at once, and pairing with one while connected to another, only through their relays,
// as `Route::RelaysOnly` says why. A relay passes a key's packets to the one endpoint that last took the key's place there,
// so a device dials every hub from one endpoint.

/// Well past an answer through a relay on this machine, which takes a few milliseconds.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

async fn paired(running: &Running, key: &ClientKey) -> client_dial::PairedHub {
    let (link, key) = (running.local.pairing_start().unwrap().link, key.clone());
    tokio::task::spawn_blocking(move || client_dial::pair(&link, &key, Route::RelaysOnly, "Desktop").unwrap())
        .await
        .unwrap()
}

async fn connected(hub: &client_dial::PairedHub, key: &ClientKey) -> Connection {
    let (hub, key) = (hub.clone(), key.clone());
    tokio::task::spawn_blocking(move || client_dial::connect(&hub, &key, Route::RelaysOnly, "desktop").unwrap())
        .await
        .unwrap()
}

/// Whether the hub answers on `connection` in [`ANSWERS_WITHIN`]. Another thread asks, which is left behind if the
/// hub never answers, since a runtime waits for its blocking tasks as it ends.
fn answers(connection: &Connection) -> bool {
    let (connection, (answered, answer)) = (connection.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || answered.send(connection.hub_status().is_ok()));
    answer.recv_timeout(ANSWERS_WITHIN).unwrap_or(false)
}

/// Whether the second hub is on the first's relay or its own relay, the device stays connected to both.
#[spec_link::spec("hubs.md", "a-paired-device-reaches-its-hub-wherever-both-have-the-internet")]
#[tokio::test(flavor = "multi_thread")]
async fn a_device_connected_to_a_hub_stays_so_as_it_pairs_with_and_connects_to_another() {
    for same_relay in [true, false] {
        let first = Running::start().await;
        let second = if same_relay { first.beside() } else { Running::start().await };
        let key = ClientKey::make();
        let on_first = connected(&paired(&first, &key).await, &key).await;

        let on_second = connected(&paired(&second, &key).await, &key).await;

        assert!(answers(&on_first), "the first hub stopped answering, on the same relay: {same_relay}");
        assert!(answers(&on_second), "the second hub didn't answer, on the same relay: {same_relay}");
    }
}
