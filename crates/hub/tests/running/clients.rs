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
    process::testing::repository_with_a_commit(&path);
    let project = running.local.repo_add(path.to_str().unwrap()).unwrap();
    // Read counters directly. Constructing a client Hub also subscribes to legacy records,
    // which can deliver a separate JSON copy of this same name during the measurement.
    let pairing = running.local.pairing_start().unwrap();
    let peer = crate::Device::via(&pairing.link, Route::RelaysOnly).await;
    peer.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let dialed = peer.endpoint.negotiate(&peer.hub, client_endpoint::Offer::Application).await.unwrap();
    let traffic = dialed.connection().clone();
    let channel = client_dial::Channel::new(dialed, None);
    let device = channel
        .connect(client_core::Introduction::on("desktop", "desktop"), std::time::Instant::now() + WITHIN)
        .unwrap();
    // Long enough to cross a page boundary and dwarf the QUIC and relay overhead.
    let name = "Project-".repeat(12 * 1024);
    let size = u64::try_from(name.len()).unwrap();
    let rename = Rename { project: project.id, name: name.clone() };
    let before = traffic.stats();

    let saved = device.send_project_rename(rename).unwrap();
    let projects = ProjectsClient::new(device.application_client().unwrap().clone());
    let list = projects.summaries().snapshot().await.unwrap();
    let after = traffic.stats();

    assert_eq!(list.projects[0].name, name);
    assert_eq!(saved, RenameOutcome::Renamed);
    let sent = after.udp_tx.bytes - before.udp_tx.bytes;
    let received = after.udp_rx.bytes - before.udp_rx.bytes;
    assert!((1..size).contains(&sent), "sent {sent} bytes for a {size}-byte name");
    assert!((1..size).contains(&received), "received {received} bytes for a {size}-byte name");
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
async fn a_paired_client_can_inspect_and_stop_the_hub_through_a_relay() {
    let mut running = Running::start().await;
    let key = ClientKey::make();
    let hub = paired(&running, &key).await;
    let pid = running.local.hub_status().unwrap().pid;
    let device = connected(&hub, &key).await;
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
    let device = connected(&hub, &key).await;
    let pid = device.hub_status().unwrap().pid;
    running.local.device_revoke(&id).unwrap();
    let refused = device.stop_hub().unwrap_err();
    assert!(refused.is_unauthorized() || matches!(refused, client_core::ClientError::Disconnected), "{refused}");
    assert_eq!(running.local.hub_status().unwrap().pid, pid);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_client_recovers_the_only_winner_even_without_either_join_reply() {
    let running = Running::start().await;
    let key = ClientKey::make();
    let desktop = connected(&paired(&running, &key).await, &key).await;
    assert!(desktop.application_client().is_some());
    let invitation = desktop.pairing_start().unwrap();
    let first = crate::Device::of(&invitation.link).await;
    let second = crate::Device::of(&invitation.link).await;
    let code = invitation.link.code.as_str();
    // Discard both outcomes. Only the later watch knows which key the hub granted access to.
    let _ = tokio::join!(first.pair(code, "Phone"), second.pair(code, "Tablet"));

    let received = tokio::time::timeout(ANSWERS_WITHIN, desktop.pairing_wait(&invitation)).await.unwrap().unwrap();
    let (winner, other) = if received.id.as_str() == first.key.public() { (first, second) } else { (second, first) };
    assert_eq!(received.id.as_str(), winner.key.public());
    let _admitted = crate::dialed(&winner).await;
    assert!(crate::refused(other.dial().await).await);
    assert!(matches!(other.pair(code, "Again").await, Err(client_endpoint::DialError::Refused(_))));

    // The CLI runs on a plain thread. It can still recover a result completed before it started waiting.
    let reread = std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        client_dial::block_on(desktop.pairing_wait(&invitation)).unwrap().unwrap()
    });
    waiting::task::until(WITHIN, "the late watch never finished", || reread.is_finished()).await;
    assert_eq!(reread.join().unwrap(), received);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_cannot_take_an_invitation_or_a_late_reply_to_another_hub() {
    use client_core::ClientError::Disconnected;

    let first = Running::start().await;
    let second = first.beside();
    let app = client_core::Hub::caught_up_on(&first.local);
    let invitation = app.pairing_start().await.unwrap();
    let late = app.pairing_start();

    app.carry_on_to(&second.local);

    assert!(matches!(late.await, Err(Disconnected)));
    let wait = app.pairing_wait(&invitation, || panic!("unexpected dial"));
    assert!(matches!(wait.await, Err(Disconnected)));
    assert!(matches!(second.local.pairing_wait(&invitation).await, Err(Disconnected)));
}

// Goes at client protocol 7, along with the separate waiting connection.
#[tokio::test(flavor = "multi_thread")]
async fn six_still_waits_by_code_on_the_cli_and_on_a_separate_desktop_connection() {
    let running = Running::start().await;
    let open = |paths: &protocol::paths::Paths| {
        let client = local_hub::open_local(paths)?;
        client.hello("test".into())?;
        Ok::<_, client_core::ClientError>(client)
    };
    let client = open(&running.paths).unwrap();
    assert!(client.application_client().is_none());
    let app = client_core::Hub::caught_up_on(&client);
    let invitation = app.pairing_start().await.unwrap();
    let device = crate::Device::of(&invitation.link).await;
    let paths = running.paths.clone();
    let wait = app.pairing_wait(&invitation, move || open(&paths));
    let pair = device.pair(invitation.link.code.as_str(), "Phone");

    let (seen, joined) = tokio::time::timeout(WITHIN, async { tokio::join!(wait, pair) }).await.unwrap();
    let id = joined.unwrap();
    assert_eq!(seen.unwrap().id, id);
    assert_eq!(client.pairing_wait(&invitation).await.unwrap().id, id);

    // A fresh dial can negotiate 7. Don't pass a code from 6 to its companion.
    let paths = running.paths.clone();
    let upgraded = app.pairing_wait(&invitation, move || local_hub::connect_local(&paths, "test"));
    assert!(matches!(upgraded.await, Err(client_core::ClientError::Disconnected)));
    assert!(answers(&client));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_outline_is_refused_on_both_links_and_seven_has_no_second_watch() {
    use protocol::client::log::{SessionCompactionList, SessionPromptList};
    use protocol::client::transcripts::{OutlineCursor, OutlineOutcome, TranscriptsClient};
    use protocol::model::SessionId;

    let running = Running::start().await;
    let link = running.local.application_client().unwrap().clone();
    let id = SessionId::from("absent");
    let input = rrpc::encode((&id, None::<OutlineCursor>)).unwrap();
    let request = link.request("Transcripts.outline", input, None);
    let raw = rrpc::Read::<OutlineOutcome, ()>::new(link.clone(), request);
    assert_eq!(raw.watch().await.err(), Some(rrpc::Error::Unsupported));
    let client = TranscriptsClient::new(link);
    assert_eq!(client.outline(id, None).snapshot().await, Ok(OutlineOutcome::TranscriptMissing));

    // Goes at client protocol 7.
    let six = local_hub::open_local(&running.paths).unwrap();
    six.hello("test".into()).unwrap();
    assert!(six.application_client().is_none());
    for error in [
        six.call(SessionPromptList { id: "absent".into() }).unwrap_err(),
        six.call(SessionCompactionList { id: "absent".into() }).unwrap_err(),
    ] {
        assert!(matches!(error, client_core::ClientError::Api(e) if e.code == protocol::client::ErrorCode::NotFound));
    }
    assert!(answers(&six) && answers(&running.local));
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
