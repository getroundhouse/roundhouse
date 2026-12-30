//! A device pairs with a hub by the code in its link and dials it by its key, through a relay, as
//! `docs/decisions/clients-dial-the-hub.md` says. The same list admits it as a client on the hub's machine, on both
//! endpoints.

#![cfg(test)]

mod running;

use std::time::Instant;

use client_core::Connection;
use client_endpoint::{ClientEndpoint, ClientKey, DialError, Dialed, Offer, PairedEndpoint, Route, not_listed};
use protocol::client::chat_controls::ChatControlsClient;
use protocol::client::voice::{VoiceChat, VoiceClient};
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
        Self::via(link, Route::Any).await
    }

    async fn via(link: &PairingLink, route: Route) -> Self {
        let (key, hub) = (ClientKey::make(), Running::address(link));
        let endpoint = PairedEndpoint::of(&key, route, &hub).await.unwrap();
        Self { key, endpoint, hub }
    }

    async fn pair(&self, code: &str, name: &str) -> Result<protocol::model::DeviceId, DialError> {
        let request = PairRequest { discovery: false, code: PairingCode::from(code), device_name: name.to_string() };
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
            client_7_companion: false,
            durable_retries_v1: false,
            streams: false,
            protocol_version: CLIENT_PROTOCOL_VERSION,
            client: "device".into(),
            oldest_protocol_version: None,
            device,
        };
        let reply = asking.ask(ClientRequest::Hello(hello)).await;
        assert!(
            matches!(&reply, ReplyOutcome::Response(ClientResponse::Hello(answer)) if !answer.streams),
            "{reply:?}"
        );
        asking
    }

    async fn ask(&mut self, request: ClientRequest) -> ReplyOutcome {
        let id = self.next;
        self.next += 1;
        connection_iroh::write_frame(&mut self.dialed.send, &ClientFrame { id, request }).await.unwrap();
        loop {
            let frame: HubFrame = tokio::time::timeout(WITHIN, connection_iroh::read_frame(&mut self.dialed.recv))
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

/// Whether the hub refused the dial in the handshake: the dial fails as [`DialError::NotListed`], or the connection
/// closes with the not-listed code before anything is answered. A client that took it for any other failure would retry
/// for ever.
async fn refused(dialed: Result<Dialed, DialError>) -> bool {
    match dialed {
        Err(error) => matches!(error, DialError::NotListed),
        Ok(dialed) => {
            tokio::time::timeout(WITHIN, dialed.connection.closed()).await.is_ok_and(|closed| not_listed(&closed))
        }
    }
}

/// The hub records the key the handshake proved, under the name it paired with, whatever the hello says.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_paired_is_listed_and_admitted_on_both_endpoints_by_the_key_it_proved() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;

    let paired = device.pair(pairing.link.code.as_str(), "Ada’s iPhone").await.unwrap();
    let again = device.pair(pairing.link.code.as_str(), "Ada’s iPhone").await;

    assert_eq!(paired.as_str(), device.key.public());
    assert!(matches!(again, Err(DialError::Refused(_))), "a code pairs once: {again:?}");
    assert_eq!(running.local.pairing_wait(&pairing).await.unwrap().id, paired);
    assert!(
        running.list().lines().any(|line| line == format!("{} Ada’s iPhone", device.key.public())),
        "{}",
        running.list()
    );
    // Through the relay, where it pairs, and then on the loopback endpoint, which the same list admits.
    let claim = protocol::model::ClientDevice { id: "someone-else".into(), name: "Someone else".into() };
    let _through_the_relay = Asking::hello(device.dial().await.unwrap(), Some(claim)).await;
    let on_loopback = ClientEndpoint::bind(&device.key).await.unwrap();
    let address_file = running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    let _on_the_hubs_machine = Asking::hello(on_loopback.dial(&address_file).await.unwrap(), None).await;
    let listed = running.local.device_list().unwrap();

    let ours: Vec<_> = listed.iter().filter(|listed| listed.id == paired).collect();
    assert_eq!(ours.len(), 1, "{listed:?}");
    assert_eq!(ours[0].name, "Ada’s iPhone");
    assert_eq!(ours[0].connections, 2, "both connections are the one key's");
    assert!(listed.iter().all(|listed| listed.id.as_str() != "someone-else"), "{listed:?}");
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

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_device_closes_its_live_connection_at_once() {
    use protocol::client::pairing::{PairingClient, StartOutcome, Status};

    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.link.code.as_str(), "Ada’s iPhone").await.unwrap();
    let mut asking = dialed(&device).await;
    assert!(matches!(asking.ask(ClientRequest::HubStatus).await, ReplyOutcome::Response(_)));

    let wire = device.endpoint.negotiate(&device.hub, client_endpoint::Offer::Application).await.unwrap();
    let app = client_dial::Channel::new(wire, running.runtime.clone(), None)
        .connect("desktop".into(), Instant::now() + WITHIN)
        .unwrap();
    let pairing = app.application_client::<PairingClient>().unwrap();
    let StartOutcome::Created(invitation) = pairing.start().await.unwrap() else { panic!("no invitation") };
    let rrpc::Admission::Accepted(mut status) = pairing.status(invitation.id).watch().await.unwrap() else {
        panic!("watch refused")
    };
    assert!(matches!(status.initial, Status::Waiting { .. }));

    running.local.device_revoke(&id).unwrap();

    assert!(tokio::time::timeout(WITHIN, status.next()).await.unwrap().is_err());
    waiting::task::for_signal(
        "the connection stayed open after the device was revoked",
        asking.dialed.connection.closed(),
    )
    .await;
    assert!(!running.list().contains(&device.key.public()), "{}", running.list());
    assert!(running.local.device_list().unwrap().iter().all(|listed| listed.id != id));
    assert!(refused(device.dial().await).await, "a revoked key was admitted");
}

/// A client on the hub's machine that listed itself is admitted, but isn't a device that paired.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_list_holds_only_those_that_paired() {
    let running = Running::start().await;
    let own = ClientKey::make();
    hub_endpoint::client_list::add(&running.paths.authorized_clients, &own.public(), "desktop").unwrap();
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.link.code.as_str(), "Ada’s iPhone").await.unwrap();

    let listed = running.local.device_list().unwrap();

    assert_eq!(listed.iter().map(|listed| &listed.id).collect::<Vec<_>>(), [&id], "{listed:?}");
    assert!(running.list().contains(&own.public()), "{}", running.list());
}

/// The device list and relay address survive a hub update.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_paired_is_admitted_again_by_the_hub_that_follows() {
    let mut running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.link.code.as_str(), "Ada’s iPhone").await.unwrap();

    running.restart();

    let mut asking = dialed(&device).await;
    assert!(matches!(asking.ask(ClientRequest::HubStatus).await, ReplyOutcome::Response(_)));
    let listed = running.local.device_list().unwrap();
    assert!(listed.iter().any(|listed| listed.id == id && listed.name == "Ada’s iPhone"), "{listed:?}");
}

/// A device is the key it proved, through the relay or on the hub's machine, whatever its hello says.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_a_request_is_from_is_the_key_it_proved_on_either_endpoint() {
    let running = Running::start().await;
    let path = running.dir.path().join("checkout");
    let project = running.seed_project(&path);
    let workspace = protocol::model::Workspace { project_id: project.id, ..protocol::fixtures::workspace("w") };
    let placement = hub::store::WorkspacePlacement::local_checkout(path.to_str().unwrap());
    let chat = protocol::model::ChatId::from("s");
    let store = hub::store::Store::open(&running.paths.database, &running.paths.backups_dir).unwrap();
    store.insert_workspace(&workspace, &placement, None).unwrap().unwrap();
    store.seed_history(&workspace.id, &chat, 1, &[], false).unwrap();
    drop(store);

    let pairing = running.local.pairing_start().unwrap();
    let device = Device::via(&pairing.link, Route::RelaysOnly).await;
    let name = "Ada’s iPhone";
    let id = device.pair(pairing.link.code.as_str(), name).await.unwrap();

    let on_loopback = ClientEndpoint::bind(&device.key).await.unwrap();
    let address_file = running.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    let relay = device.endpoint.negotiate(&device.hub, Offer::Application).await.unwrap();
    let local = on_loopback.negotiate(&address_file, Offer::Application).await.unwrap();
    let claim = client_core::Introduction::on("test", "Someone else");
    for (wire, hello, paired_name) in [(relay, claim, Some(name)), (local, "test".into(), None)] {
        let app = client_dial::Channel::new(wire, running.runtime.clone(), None)
            .connect(hello, Instant::now() + WITHIN)
            .unwrap();
        let voice = app.application_client::<VoiceClient>().unwrap();
        voice.start(chat.clone()).await.unwrap().unwrap();

        let active = voice.active().snapshot().await.unwrap();
        assert_eq!(active.chats, [VoiceChat { id: chat.clone(), device: id.clone(), closed: false }]);
        if let Some(expected) = paired_name {
            let controls = app.application_client::<ChatControlsClient>().unwrap();
            let state = controls.state(chat.clone()).snapshot().await.unwrap();
            assert_eq!(state.interaction.device().unwrap().name, expected);
        }
        voice.end(chat.clone()).await.unwrap().unwrap();
        assert!(voice.active().snapshot().await.unwrap().chats.is_empty());
    }
}

/// Connects as a paired device, as an app does, with what pairing gave it.
struct Paired {
    runtime: tokio::runtime::Handle,
    hub: Option<client_dial::PairedHub>,
    key: ClientKey,
}

impl client_core::link::Connect for Paired {
    type Failure = String;
    type With = ();

    fn connect(&mut self) -> Result<(Connection, ()), client_core::link::Refused<String>> {
        let Some(hub) = &self.hub else {
            return Err(client_core::link::Refused::for_a_person("offline".into()));
        };
        client_dial::connect(&self.runtime, hub, &self.key, Route::Any, "test")
            .map(|client| (client, ()))
            .map_err(|e| client_core::link::Refused::by(&e, e.to_string()))
    }

    fn lost(&self, lost: &client_core::link::Lost) -> String {
        lost.to_string()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_incomplete_call_doesnt_hold_up_another_call_or_control() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let mut peer = Asking { dialed: device.dial().await.unwrap(), next: 1 };
    let hello = Hello {
        client_7_companion: false,
        durable_retries_v1: false,
        streams: true,
        protocol_version: CLIENT_PROTOCOL_VERSION,
        client: "phone".into(),
        oldest_protocol_version: None,
        device: None,
    };
    let answer = peer.ask(ClientRequest::Hello(hello)).await;
    assert!(matches!(answer, ReplyOutcome::Response(ClientResponse::Hello(reply)) if reply.streams));
    let connection = peer.dialed.connection.clone();
    let (mut held, _reply) = connection.open_bi().await.unwrap();
    held.write_all(br#"{"method":"workspace_file_read","#).await.unwrap();

    let calls = connection_rpc::Calls::new(connection);
    let call = |bytes| calls.call(bytes, protocol::rpc::Route::Call);
    let reply = tokio::time::timeout(WITHIN, call(br#"{"method":"agent_list"}"#)).await.unwrap().unwrap();
    assert_eq!(
        protocol::frame::decode::<serde_json::Value>(&reply).unwrap(),
        serde_json::json!({"response":{"agents":[]}})
    );
    for bytes in [br#"{"method":"newer"}"#.as_slice(), br#"{"method":"comment_list","workspace_id":"w"}"#] {
        let answer = call(bytes).await.unwrap();
        let outcome: protocol::client::Outcome<()> = protocol::frame::decode(&answer).unwrap();
        assert_eq!(outcome.into_result().unwrap_err().code, ErrorCode::Unsupported);
    }
    let refused = call(br#"{"method":"hub_shutdown"}"#).await.unwrap();
    let refused = protocol::frame::decode::<protocol::client::Outcome<()>>(&refused).unwrap();
    assert_eq!(refused.into_result().unwrap_err().code, ErrorCode::InvalidRequest);
    held.reset(0u32.into()).unwrap();
    assert!(matches!(peer.ask(ClientRequest::HubStatus).await, ReplyOutcome::Response(ClientResponse::HubStatus(_))));
}
