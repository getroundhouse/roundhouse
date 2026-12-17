use std::time::Duration;

use client_core::Connection;
use client_endpoint::{ClientKey, Route};

use super::{Running, WITHIN};

// A device connected to several hubs at once, and pairing with one while connected to another, only through their
// relays, as `Route::RelaysOnly` says why. A relay passes a key's packets to the one endpoint that last took the key's
// place there, so a device dials every hub from one endpoint.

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

#[tokio::test(flavor = "multi_thread")]
async fn the_hub_only_accepts_compression_when_the_client_offers_it_alongside_binary_calls() {
    use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, Hello, ReplyOutcome, Rrpc};

    use crate::{Asking, Device};

    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.code.as_str(), "phone").await.unwrap();

    // Even an explicit companion marker on the legacy ALPN cannot retire its client count.
    for (projects_v1, zstd_v1, companion) in
        [(true, false, false), (false, true, false), (true, true, false), (true, true, true)]
    {
        let mut peer = Asking { dialed: device.dial().await.unwrap(), next: 1 };
        let hello = Hello {
            rrpc: Rrpc { companion, projects_v1, zstd_v1 },
            durable_retries_v1: true,
            streams: true,
            protocol_version: CLIENT_PROTOCOL_VERSION,
            client: "phone".into(),
            oldest_protocol_version: None,
            device: None,
        };
        let answer = peer.ask(ClientRequest::Hello(hello)).await;
        let ReplyOutcome::Response(ClientResponse::Hello(reply)) = answer else { panic!("{answer:?}") };
        assert!(!reply.rrpc.companion);
        assert_eq!(reply.rrpc.projects_v1, projects_v1);
        assert_eq!(reply.rrpc.zstd_v1, projects_v1 && zstd_v1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_client_compresses_a_large_rename_its_reply_and_the_snapshot_pages() {
    use protocol::client::projects::{Rename, RenameOutcome};

    let running = Running::start().await;
    let path = running.dir.path().join("checkout");
    process::testing::repository_with_a_commit(&path);
    let project = running.local.repo_add(path.to_str().unwrap()).unwrap();
    // Read counters directly. Constructing a client Hub also subscribes to legacy records,
    // which can deliver a separate JSON copy of this same name during the measurement.
    let pairing = running.local.pairing_start().unwrap();
    let peer = crate::Device::via(&pairing.link, Route::RelaysOnly).await;
    peer.pair(pairing.code.as_str(), "phone").await.unwrap();
    let dialed = peer.endpoint.negotiate(&peer.hub, client_endpoint::Offer::Application).await.unwrap();
    let traffic = dialed.connection().clone();
    let channel = client_dial::Channel::new(dialed, None);
    let device = channel
        .connect(client_core::Introduction::on("desktop", "desktop"), std::time::Instant::now() + WITHIN)
        .unwrap();
    // Long enough to cross a page boundary and dwarf the QUIC and relay overhead.
    let name = "Project-".repeat(12 * 1024);
    let size = u64::try_from(name.len()).unwrap();
    let rename = device.prepare_project_rename(Rename { project: project.id, name: name.clone() }).unwrap();
    let before = traffic.stats();

    let saved = device.send_project_rename(&rename).unwrap();
    let list = device.project_summaries(project.rev).unwrap();
    let after = traffic.stats();

    assert_eq!(list.projects[0].name, name);
    assert_eq!(saved.value, RenameOutcome::Renamed { name });
    let sent = after.udp_tx.bytes - before.udp_tx.bytes;
    let received = after.udp_rx.bytes - before.udp_rx.bytes;
    assert!((1..size).contains(&sent), "sent {sent} bytes for a {size}-byte name");
    assert!((1..size).contains(&received), "received {received} bytes for two copies of a {size}-byte name");
}

/// Whether the hub answers on `connection` in [`ANSWERS_WITHIN`]. Another thread asks, which is left behind if the
/// hub never answers, since a runtime waits for its blocking tasks as it ends.
fn answers(connection: &Connection) -> bool {
    let (connection, (answered, answer)) = (connection.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || answered.send(connection.hub_status().is_ok()));
    answer.recv_timeout(ANSWERS_WITHIN).unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_app_can_list_mcp_oauth_clients_for_a_project_in_its_records() {
    use protocol::client::mcp_oauth::Clients;

    let running = Running::start().await;
    let path = running.dir.path().join("checkout");
    process::testing::repository_with_a_commit(&path);
    let project = running.local.repo_add(path.to_str().unwrap()).unwrap();
    let key = ClientKey::make();
    let saved = paired(&running, &key).await;
    let app = client_core::OnHub::connect(move || client_dial::connect(&saved, &key, Route::RelaysOnly, "desktop"));
    let hub = app.hub();
    waiting::task::until(WITHIN, "the app to catch up on records", || hub.caught_up()).await;
    let round = hub.round();
    assert!(hub.records().unwrap().snapshot().project(&project.id).is_some());

    let available = hub.has_mcp_oauth();
    let clients = hub.oauth_clients(project.id).recv().await;

    assert_eq!(hub.round(), round);
    assert!(available, "MCP OAuth unavailable on a ready connection, query returned {clients:?}");
    assert_eq!(clients.unwrap(), Clients::List(Vec::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_can_stop_the_hub_and_manage_devices() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let device = connected(&paired(&running, &key).await, &key).await;

    // The client accepts a disconnect during shutdown. Check separately that the hub actually exited.
    let requests = std::thread::spawn(move || {
        device.pairing_start().unwrap();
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
        let on_first = connected(&paired(&first, &key).await, &key).await;

        let on_second = connected(&paired(&second, &key).await, &key).await;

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
    let first = connected(&hub, &key).await;
    let operation = first.prepare(draft("before")).unwrap();
    assert_eq!(first.call_prepared(&operation).unwrap().text, "before");
    drop(first);
    let other = Running::start().await;
    let elsewhere = connected(&paired(&other, &key).await, &key).await;
    assert!(matches!(elsewhere.call_prepared(&operation), Err(client_core::ClientError::Api(error))
        if error.code == protocol::client::ErrorCode::Unavailable));
    let second = connected(&hub, &key).await;
    let after = second.call(draft("after")).unwrap();
    assert_eq!(second.call_prepared(&operation).unwrap(), after);
    assert_eq!(after.text, "after");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_admin_can_inspect_and_stop_the_hub_through_a_relay() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let pid = running.local.hub_status().unwrap().pid;
    tokio::task::spawn_blocking(move || {
        let admin = client_dial::admin(&hub, &key, Route::RelaysOnly).unwrap();
        assert_eq!(admin.status().unwrap().pid, pid);
        admin.stop().unwrap();
    })
    .await
    .unwrap();
    running.stopped();
}

#[tokio::test(flavor = "multi_thread")]
async fn revocation_cannot_be_mistaken_for_a_successful_admin_shutdown() {
    let running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let id = key.public().into();
    let admin =
        tokio::task::spawn_blocking(move || client_dial::admin(&hub, &key, Route::RelaysOnly).unwrap()).await.unwrap();
    let pid = admin.status().unwrap().pid;
    running.local.device_revoke(&id).unwrap();
    let refused = admin.stop().unwrap_err();
    assert!(refused.is_unauthorized(), "{refused}");
    assert_eq!(running.local.hub_status().unwrap().pid, pid);
}
