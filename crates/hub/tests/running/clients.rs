use client_core::Connection;
use client_endpoint::{ClientKey, Route};

use super::{Running, WITHIN};

// A device connected to several hubs at once, and pairing with one while connected to another, only through their
// relays, as `Route::RelaysOnly` says why. A relay passes a key's packets to the one endpoint that last took the key's
// place there, so a device dials every hub from one endpoint.

async fn paired(running: &Running, key: &ClientKey) -> client_dial::PairedHub {
    let (link, key) = (running.local.pairing_start().unwrap().link, key.clone());
    let runtime = running.runtime.clone();
    tokio::task::spawn_blocking(move || client_dial::pair(&runtime, &link, &key, Route::RelaysOnly, "Desktop").unwrap())
        .await
        .unwrap()
}

async fn connected(runtime: &tokio::runtime::Handle, hub: &client_dial::PairedHub, key: &ClientKey) -> Connection {
    let (runtime, hub, key) = (runtime.clone(), hub.clone(), key.clone());
    tokio::task::spawn_blocking(move || {
        client_dial::connect(&runtime, &hub, &key, Route::RelaysOnly, "desktop").unwrap()
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_legacy_connection_cannot_claim_to_be_the_companion_of_a_client_on_seven() {
    use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, Hello, ReplyOutcome};

    use crate::{Asking, Device};

    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.link.code.as_str(), "phone").await.unwrap();

    let mut peer = Asking { dialed: device.dial().await.unwrap(), next: 1 };
    let hello = Hello {
        client_7_companion: true,
        durable_retries_v1: true,
        streams: true,
        protocol_version: CLIENT_PROTOCOL_VERSION,
        client: "phone".into(),
        oldest_protocol_version: None,
        device: None,
    };
    let answer = peer.ask(ClientRequest::Hello(hello)).await;
    let ReplyOutcome::Response(ClientResponse::Hello(reply)) = answer else { panic!("{answer:?}") };
    assert!(!reply.client_7_companion);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_client_compresses_a_large_rename_and_the_snapshot_pages() {
    use protocol::client::projects::{ProjectsClient, Rename, RenameOutcome};

    let running = Running::start().await;
    let path = running.dir.path().join("checkout");
    let project = running.seed_project(&path);
    // Read counters directly. Constructing a client Hub also subscribes to legacy records,
    // which can deliver a separate JSON copy of this same name during the measurement.
    let pairing = running.local.pairing_start().unwrap();
    let peer = crate::Device::via(&pairing.link, Route::RelaysOnly).await;
    peer.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let dialed = peer.endpoint.negotiate(&peer.hub, client_endpoint::Offer::Application).await.unwrap();
    let traffic = dialed.connection().clone();
    let channel = client_dial::Channel::new(dialed, running.runtime.clone(), None);
    let device = channel
        .connect(client_core::Introduction::on("desktop", "desktop"), std::time::Instant::now() + WITHIN)
        .unwrap();
    // Long enough to cross a page boundary and dwarf the QUIC and relay overhead.
    let name = "Project-".repeat(12 * 1024);
    let size = u64::try_from(name.len()).unwrap();
    let rename = Rename { project: project.id, name: name.clone() };
    let before = traffic.stats();

    let saved = device.send(|api: ProjectsClient| api.rename(rename)).await.unwrap();
    let projects = device.application_client::<ProjectsClient>().unwrap();
    let list = projects.summaries().snapshot().await.unwrap();
    let after = traffic.stats();

    assert_eq!(list.projects[0].name, name);
    assert_eq!(saved, RenameOutcome::Renamed);
    let sent = after.udp_tx.bytes - before.udp_tx.bytes;
    let received = after.udp_rx.bytes - before.udp_rx.bytes;
    assert!((1..size).contains(&sent), "sent {sent} bytes for a {size}-byte name");
    assert!((1..size).contains(&received), "received {received} bytes for a {size}-byte name");
}

/// Whether the hub answers on `connection` within [`waiting::LIMIT`]. Another thread asks, which is left behind if the
/// hub never answers, since a runtime waits for its blocking tasks as it ends.
fn answers(connection: &Connection) -> bool {
    let (connection, (answered, answer)) = (connection.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || answered.send(connection.hub_status().is_ok()));
    answer.recv_timeout(waiting::LIMIT).unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_app_can_list_mcp_oauth_clients_for_a_project_in_its_records() {
    use protocol::client::mcp_oauth::{Clients, McpOAuthClient};

    let running = Running::start().await;
    let path = running.dir.path().join("checkout");
    let project = running.seed_project(&path);
    let key = ClientKey::make();
    let saved = paired(&running, &key).await;
    let runtime = running.runtime.clone();
    let app =
        client_core::OnHub::connect(move || client_dial::connect(&runtime, &saved, &key, Route::RelaysOnly, "desktop"));
    let hub = app.hub();
    waiting::task::until(WITHIN, "the app to catch up on records", || hub.caught_up()).await;
    let round = hub.round();
    assert!(hub.records().unwrap().snapshot().project(&project.id).is_some());

    let available = hub.has_mcp_oauth();
    let clients = hub.send(|api: McpOAuthClient| api.clients(project.id)).await;

    assert_eq!(hub.round(), round);
    assert!(available, "MCP OAuth unavailable on a ready connection, query returned {clients:?}");
    assert_eq!(clients.unwrap(), Clients::List(Vec::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_can_stop_the_hub_and_manage_devices() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let device = connected(&running.runtime, &paired(&running, &key).await, &key).await;

    let other = ClientKey::make();
    paired(&running, &other).await;
    let local = running.local.clone();

    // The reply confirms acceptance. Check separately that the hub exited.
    let requests = std::thread::spawn(move || {
        device.pairing_start().unwrap();
        let devices = device.device_list().unwrap();
        let ids = |list: &[protocol::pairing::Device]| list.iter().map(|d| d.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&devices), ids(&local.device_list().unwrap()));
        let target = devices.iter().find(|d| d.id.as_str() == other.public()).unwrap();
        device.device_revoke(&target.id).unwrap();
        let remaining = device.device_list().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id.as_str(), key.public());
        assert!(remaining[0].connections > 0);
        device.hub_status().unwrap();
        device.hub_shutdown().unwrap();
    });
    waiting::task::until(WITHIN, "the paired device's requests never finished", || requests.is_finished()).await;
    requests.join().unwrap();
    running.stopped();
}

/// Whether the second hub is on the first's relay or its own relay, the device stays connected to both.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_connected_to_a_hub_stays_so_as_it_pairs_with_and_connects_to_another() {
    for same_relay in [true, false] {
        let first = Running::start().await;
        let second = if same_relay { first.beside() } else { Running::start().await };
        let key = ClientKey::make();
        let on_first = connected(&first.runtime, &paired(&first, &key).await, &key).await;

        let on_second = connected(&second.runtime, &paired(&second, &key).await, &key).await;

        assert!(answers(&on_first), "the first hub stopped answering, on the same relay: {same_relay}");
        assert!(answers(&on_second), "the second hub didn't answer, on the same relay: {same_relay}");
        for (connection, hub) in [(&on_first, &first), (&on_second, &second)] {
            let reading = client_core::Hub::caught_up_on(connection).network();
            assert!(reading.connected);
            let network = reading.network.unwrap();
            assert!(network.direct.is_none());
            assert_eq!(network.path, Some(client_core::diagnostics::Path::Relay));
            assert_eq!(network.relay.as_deref(), hub.url.strip_prefix("http://"));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_durable_draft_retry_on_a_second_connection_preserves_the_newer_draft() {
    use protocol::client::drafts::NewWorkspaceDraftKeep;
    use protocol::model::NewWorkspaceDraftToKeep;

    let running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let draft = |text: &str| NewWorkspaceDraftKeep {
        draft: NewWorkspaceDraftToKeep { text: text.into(), ..Default::default() },
    };
    let first = connected(&running.runtime, &hub, &key).await;
    let operation = first.prepare(draft("before")).unwrap();
    assert_eq!(first.call_prepared(&operation).unwrap().text, "before");
    drop(first);
    let other = Running::start().await;
    let elsewhere = connected(&other.runtime, &paired(&other, &key).await, &key).await;
    assert!(matches!(elsewhere.call_prepared(&operation), Err(client_core::ClientError::Api(error))
        if error.code == protocol::client::ErrorCode::Unavailable));
    let second = connected(&running.runtime, &hub, &key).await;
    let after = second.call(draft("after")).unwrap();
    assert_eq!(second.call_prepared(&operation).unwrap(), after);
    assert_eq!(after.text, "after");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_client_can_inspect_and_stop_the_hub_through_a_relay() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let pid = running.local.hub_status().unwrap().pid;
    let device = connected(&running.runtime, &hub, &key).await;
    assert_eq!(device.hub_status().unwrap().pid, pid);
    device.stop_hub().unwrap();
    running.stopped();
}

#[tokio::test(flavor = "multi_thread")]
async fn revocation_cannot_be_mistaken_for_a_successful_shutdown() {
    let running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let id = key.public().into();
    let device = connected(&running.runtime, &hub, &key).await;
    let pid = device.hub_status().unwrap().pid;
    running.local.device_revoke(&id).unwrap();
    let refused = device.stop_hub().unwrap_err();
    assert!(
        refused.is_unauthorized() || matches!(refused, client_core::ClientError::Rpc(rrpc::Error::Disconnected)),
        "{refused}"
    );
    assert_eq!(running.local.hub_status().unwrap().pid, pid);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_client_recovers_the_only_winner_even_without_either_join_reply() {
    let running = Running::start().await;
    let key = ClientKey::make();
    let desktop = connected(&running.runtime, &paired(&running, &key).await, &key).await;
    assert!(desktop.has_application());
    let invitation = desktop.pairing_start().unwrap();
    let first = crate::Device::of(&invitation.link).await;
    let second = crate::Device::of(&invitation.link).await;
    let code = invitation.link.code.as_str();
    // Discard both outcomes. Only the later watch knows which key the hub granted access to.
    let _ = tokio::join!(first.pair(code, "Phone"), second.pair(code, "Tablet"));

    let received = waiting::task::for_signal("pairing wait reply", desktop.pairing_wait(&invitation)).await.unwrap();
    let (winner, other) = if received.id.as_str() == first.key.public() { (first, second) } else { (second, first) };
    assert_eq!(received.id.as_str(), winner.key.public());
    let _admitted = crate::dialed(&winner).await;
    assert!(crate::refused(other.dial().await).await);
    assert!(matches!(other.pair(code, "Again").await, Err(client_endpoint::DialError::Refused(_))));

    // The CLI runs on a plain thread. It can still recover a result completed before it started waiting.
    let runtime = running.runtime.clone();
    let reread = std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        client_dial::block_on(&runtime, desktop.pairing_wait(&invitation)).unwrap().unwrap()
    });
    waiting::task::until(WITHIN, "the late watch never finished", || reread.is_finished()).await;
    assert_eq!(reread.join().unwrap(), received);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_cannot_take_an_invitation_or_a_late_reply_to_another_hub() {
    use client_core::ClientError::Rpc;
    use rrpc::Error::Disconnected;

    let first = Running::start().await;
    let second = first.beside();
    let app = client_core::Hub::caught_up_on(&first.local);
    let invitation = app.pairing_start().await.unwrap();
    let late = app.pairing_start();

    app.carry_on_to(&second.local);

    assert!(matches!(late.await, Err(Rpc(Disconnected))));
    let wait = app.pairing_wait(&invitation);
    assert!(matches!(wait.await, Err(Rpc(Disconnected))));
    assert!(matches!(second.local.pairing_wait(&invitation).await, Err(Rpc(Disconnected))));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outline_reports_a_missing_chat_on_both_a_watch_and_a_snapshot() {
    use protocol::client::transcripts::{OutlineCursor, OutlineOutcome, TranscriptsClient};
    use protocol::model::{Seq, SessionId};

    let running = Running::start().await;
    let client = running.local.application_client::<TranscriptsClient>().unwrap();
    let id = SessionId::from("absent");
    let watch = client.outline(id.clone(), None).watch().await.unwrap();
    assert_eq!(watch.initial, OutlineOutcome::TranscriptMissing);
    assert_eq!(watch.through(), 0);
    assert_eq!(client.outline(id.clone(), None).snapshot().await, Ok(OutlineOutcome::TranscriptMissing));

    let cursor = OutlineCursor { through: Seq::new(4), from: Seq::new(2) };
    assert_eq!(client.outline(id, Some(cursor)).watch().await.err(), Some(rrpc::Error::Malformed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_versioned_client_cannot_select_another_version_in_hello() {
    use client_endpoint::{Offer, Selected};
    use protocol::client::{ClientRequest, ErrorCode, Hello, ReplyOutcome};
    use protocol::dialing::ClientProtocol;

    use crate::Device;

    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let (Selected::Client(dialed), _) =
        device.endpoint.negotiate(&device.hub, Offer::Control).await.unwrap().into_parts()
    else {
        panic!("expected a control stream");
    };
    assert_eq!(dialed.connection.alpn(), ClientProtocol::V6.alpn());
    let mut peer = crate::Asking { dialed, next: 1 };
    let hello = Hello {
        protocol_version: 5,
        oldest_protocol_version: None,
        client: "phone".into(),
        device: None,
        streams: false,
        durable_retries_v1: false,
        client_7_companion: false,
    };
    let reply = peer.ask(ClientRequest::Hello(hello)).await;
    assert!(matches!(reply, ReplyOutcome::Error(error) if error.code == ErrorCode::VersionMismatch));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_window_keeps_its_clients_and_replaces_the_status_history_after_a_restart() {
    use client_core::link::{Link, LinkState};
    use protocol::client::hub::HubClient;
    use protocol::client::switches::{HubSwitchesClient, Switch};
    use waiting::task::wait;

    let mut running = Running::start().await;
    let key = ClientKey::make();
    let saved = paired(&running, &key).await;
    let runtime = running.runtime.clone();
    let device = |hub| crate::Paired { runtime: runtime.clone(), hub, key: key.clone() };
    let link = Link::start(device(Some(saved.clone())));
    let hub = link.hub();
    let api: HubClient = hub.client();
    let switches: HubSwitchesClient = hub.client();
    let status = client_core::ListWatch::new(api.status());
    assert_eq!(hub.new_workspace_id(), None, "there's no hub to take it yet");
    wait("the window to catch up", || hub.caught_up() && status.fresh().unwrap().is_some()).await;
    assert!(hub.new_workspace_id().is_some(), "the hub it dialed takes one");
    let first = hub.round();
    link.connect_now();
    wait("a new dial", || hub.caught_up() && hub.round() != first).await;
    // Extra clients advance the old process's activity counter before the restart.
    let mut others = Vec::new();
    for _ in 0..4 {
        others.push(connected(&runtime, &saved, &key).await);
    }
    let before = api.status().snapshot().await.unwrap();
    wait("the old process's reading", || status.fresh().unwrap().is_some_and(|s| s.through >= before.through)).await;
    link.connect_with(device(None));
    wait("the network to go away", || matches!(link.state(), LinkState::Stopped(_))).await;
    assert!(!status.current().unwrap().unwrap().fresh);
    assert!(matches!(switches.set(Switch::KeepAwake, false).enqueue(), Err(rrpc::Error::Disconnected)));
    drop(others);
    running.restart();
    link.connect_with(device(Some(saved)));
    wait("the new process's complete reading", || hub.caught_up() && status.fresh().unwrap().is_some()).await;
    let after = status.fresh().unwrap().unwrap();
    assert_ne!(after.reading.started_at_ms, before.reading.started_at_ms);
    assert!(after.through < before.through);
    assert_eq!(api.status().snapshot().await.unwrap().reading.started_at_ms, after.reading.started_at_ms);
    assert!(switches.current().snapshot().await.unwrap().keep_awake);
    drop(link);
    wait("the session to end", || !hub.caught_up()).await;
    assert!(matches!(switches.set(Switch::KeepAwake, false).enqueue(), Err(rrpc::Error::Disconnected)));
}
