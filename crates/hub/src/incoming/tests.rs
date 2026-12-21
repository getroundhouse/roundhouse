//! Workers can reconnect while client requests wait for recovery. Both use the same listening endpoint.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use client_endpoint::{ClientEndpoint, ClientKey};
use connection_iroh::nearby::DiscoveryKey;
use connection_iroh::{read_frame, write_frame};
use hub_endpoint::{RelayUrls, Relays, client_list, discovery};
use protocol::client::{ClientFrame, ClientRequest, ClientResponse, HubFrame, Outcome, ReplyOutcome};
use protocol::dialing::{Admission, Admitted, HubAddress, Ticket};
use protocol::model::InstanceId;
use protocol::paths::{AUTHORIZED_CLIENTS_FILE, LOOPBACK_WORKER_ADDRESS_FILE};
use tokio::time::timeout;
use worker_endpoint::WorkerEndpoint;

use super::{Endpoint, EndpointPorts, Endpoints, Incoming};
use crate::hub::tests::hub_in;
use crate::store::tests::store_with_session;

const WITHIN: Duration = Duration::from_secs(10);

#[tokio::test]
async fn revocation_with_failed_cleanup_keeps_the_other_devices_published_without_rereading_them() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let Incoming::Network(endpoints) = &hub.incoming else { panic!("expected network endpoints") };
    let secrets = dir.path().join("discovery");
    let list = dir.path().join(AUTHORIZED_CLIENTS_FILE);
    let phone = ClientKey::make().public();
    let tablet = ClientKey::make().public();
    for (key, name, byte) in [(&phone, "phone", 1), (&tablet, "tablet", 2)] {
        client_list::add(&list, key, name).unwrap();
        discovery::save(&secrets, key.parse().unwrap(), &DiscoveryKey::from_bytes([byte; 32])).unwrap();
    }
    hub.incoming.restore_discovery().await;
    let published = endpoints.discovery.keys.subscribe();
    assert_eq!(published.borrow().len(), 2);
    let (_link, revoked) = hub.admit_listed(&phone).await.unwrap();

    // Deletion will fail for the phone. The tablet's key is now only available in memory.
    std::fs::remove_file(secrets.join(&phone)).unwrap();
    std::fs::create_dir(secrets.join(&phone)).unwrap();
    std::fs::remove_file(secrets.join(&tablet)).unwrap();
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    hub.revoke_device(&manager, phone.as_str().into()).await.unwrap();

    assert!(*revoked.borrow());
    assert!(hub.admit_listed(&phone).await.is_err());
    assert_eq!(published.borrow().len(), 1);
    assert!(published.borrow().keys().any(|id| id.to_string() == tablet));
}

async fn listed(dir: &Path) -> ClientEndpoint {
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    hub_endpoint::client_list::add(&dir.join(AUTHORIZED_CLIENTS_FILE), &client.key(), "desktop").unwrap();
    client
}

async fn worker(incoming: &Incoming) -> (WorkerEndpoint, Ticket) {
    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let worker = WorkerEndpoint::bind(&ticket.hub, None, None, WITHIN).await.unwrap();
    (worker, ticket)
}

#[tokio::test]
async fn the_worker_reaches_its_instance_while_a_client_waits_for_the_hub_to_start_serving() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let Incoming::Network(endpoints) = &hub.incoming else { panic!("expected network endpoints") };
    let (worker, ticket) = worker(&hub.incoming).await;
    let client = listed(dir.path()).await;
    let mut waiting = client.dial(&dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE)).await.unwrap();
    write_frame(
        &mut waiting.send,
        &ClientFrame {
            id: 1,
            request: ClientRequest::Hello(protocol::client::Hello {
                protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
                oldest_protocol_version: None,
                client: "desktop".into(),
                device: None,
                streams: false,
                durable_retries_v1: false,
                client_7_companion: false,
            }),
        },
    )
    .await
    .unwrap();

    let v7 = worker.dial_v7().await.expect("the shipped listener negotiates Worker 7");
    v7.close(0u32.into(), b"done");
    let connection = worker.dial().await.unwrap();
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    write_frame(&mut send, &Admission { secret: ticket.secret }).await.unwrap();
    let admitted: Outcome<Admitted> = timeout(WITHIN, read_frame(&mut recv)).await.unwrap().unwrap();
    assert!(matches!(admitted, Outcome::Response(_)));
    let id = InstanceId::from("w");
    let arrived = hub.incoming.workers().take(&id, WITHIN).await.unwrap();
    assert_eq!(arrived.instance_id, id);
    assert_eq!(hub.clients.load(Ordering::Relaxed), 0);

    let serving = endpoints.serve_clients(hub.clone()).unwrap();
    let answer: HubFrame = timeout(WITHIN, read_frame(&mut waiting.recv)).await.unwrap().unwrap();
    assert!(matches!(answer, HubFrame::Reply { id: 1, outcome: ReplyOutcome::Response(ClientResponse::Hello(_)) }));
    serving.abort();
    endpoints.close().await;
}

#[tokio::test]
async fn stopping_refuses_both_clients_and_workers_at_the_handshake() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (worker, _) = worker(&hub.incoming).await;
    let client = listed(dir.path()).await;
    let address = dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE);
    let _waiting = client.dial(&address).await.unwrap();
    let _connected = worker.dial().await.unwrap();

    hub.incoming.refuse_more();

    assert!(timeout(WITHIN, client.dial(&address)).await.unwrap().is_err());
    assert!(timeout(WITHIN, worker.dial()).await.unwrap().is_err());
    assert!(timeout(WITHIN, worker.dial_v7()).await.unwrap().is_err());
}

#[tokio::test]
async fn a_worker_connected_before_shutdown_keeps_its_unused_ticket_for_the_next_hub() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (worker, ticket) = worker(&hub.incoming).await;
    let connection = worker.dial().await.unwrap();
    let (mut send, _recv) = connection.open_bi().await.unwrap();

    hub.incoming.refuse_more();
    write_frame(&mut send, &Admission { secret: ticket.secret.clone() }).await.unwrap();
    timeout(WITHIN, connection.closed()).await.unwrap();

    // A fresh key can only be admitted by an unused ticket.
    let next = hub
        .blocking(move |store| store.admit_worker(&ticket.secret, "another-worker", Instant::now() + WITHIN))
        .await
        .unwrap();
    assert!(matches!(next, crate::store::WorkerAdmission::Admitted(id) if id == InstanceId::from("w")));
}

#[tokio::test]
async fn one_local_application_counts_until_the_dialer_drops_it() {
    use client_core::{ControlConnection, Introduction};
    use client_endpoint::Offer;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let Incoming::Network(endpoints) = &hub.incoming else { panic!("expected network endpoints") };
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    let serving = endpoints.serve_clients(hub.clone()).unwrap();
    let address = dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE);
    let device = listed(dir.path()).await;
    let id = device.key().into();
    let wire = device.negotiate(&address, Offer::Application).await.unwrap();
    let dialer = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let handle = dialer.handle().clone();
    let connection = tokio::task::spawn_blocking(move || {
        let local = client_dial::Channel::new(wire, handle, Some(Box::new(|| true)));
        let cli = Introduction { control: ControlConnection::Omit, .."cli".into() };
        local.connect(cli, Instant::now() + WITHIN)
    })
    .await
    .unwrap()
    .unwrap();

    assert!(connection.hub_on_this_machine());
    assert_eq!(connection.device(), Some(&id));
    assert_eq!(connection.hub_version(), hub.build().version());
    assert_eq!(connection.status().unwrap().snapshot().await.unwrap().reading.clients, 1);
    assert_eq!(hub.remote.connection_count(&id), 1);
    assert!(!hub.updates.clients.none());
    assert!(connection.start(client_core::Connection::device_list).recv().await.unwrap().is_empty());

    // An end callback can drop the last owner on the dialer's only worker.
    timeout(WITHIN, dialer.spawn(async move { drop(connection) })).await.unwrap().unwrap();
    waiting::task::until(WITHIN, "the CLI still held the hub in use", || {
        hub.updates.clients.none() && hub.status().clients == 0 && hub.remote.connection_count(&id) == 0
    })
    .await;
    tokio::task::spawn_blocking(move || dialer.shutdown_timeout(Duration::from_secs(1))).await.unwrap();

    serving.abort();
    endpoints.close().await;
}

#[tokio::test]
async fn hub_loopback_and_relayed_listeners_recover_without_recreating_endpoints() {
    let mut config = iroh_relay::server::ServerConfig::default();
    config.relay = Some(iroh_relay::server::RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = iroh_relay::server::Server::spawn(config).await.unwrap();
    let relay_url = format!("http://{}", relay.http_addr().unwrap());

    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(store_with_session(dir.path()));
    let relays = Relays::Named(RelayUrls::parse(&relay_url).unwrap());
    let endpoints = Arc::new(Endpoints::new(
        dir.path(),
        &dir.path().join(AUTHORIZED_CLIENTS_FILE),
        relays,
        EndpointPorts::PRODUCT,
        store,
    ));
    let incoming = Incoming::Network(endpoints.clone());
    let loopback = endpoints.listen(Endpoint::Loopback).await.unwrap().clone();
    let relayed = endpoints.listen(Endpoint::Relayed).await.unwrap().clone();
    let address_path = dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE);
    let initial_loopback_key = loopback.address().await.unwrap().key;
    let initial_relayed = relayed.address().await.unwrap();
    assert!(initial_relayed.relay.is_some(), "expected local relay URL on initial bind: {initial_relayed:?}");

    loopback.simulate_driver_stop().await;
    relayed.simulate_driver_stop().await;

    let client = listed(dir.path()).await;
    let dialed = waiting::task::until_ok_async(WITHIN, || client.dial(&address_path)).await;
    drop(dialed);
    client.close().await;

    let recovered_loopback = loopback.address().await.unwrap();
    assert_eq!(recovered_loopback.key, initial_loopback_key);
    assert_eq!(connection_iroh::address_file::read(&address_path).unwrap(), recovered_loopback);
    let recovered_relayed = relayed.address().await.unwrap();
    assert_eq!(recovered_relayed.key, initial_relayed.key);
    assert!(recovered_relayed.relay.is_some(), "expected local relay URL after recovery: {recovered_relayed:?}");

    let (rebound_worker, ticket) = worker(&incoming).await;
    let connection = timeout(WITHIN, rebound_worker.dial()).await.unwrap().unwrap();
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    write_frame(&mut send, &Admission { secret: ticket.secret }).await.unwrap();
    let admitted: Outcome<Admitted> = timeout(WITHIN, read_frame(&mut recv)).await.unwrap().unwrap();
    assert!(matches!(admitted, Outcome::Response(_)));
    rebound_worker.close().await;

    // Dial strictly via the local relay (`direct: Vec::new()`) so the test proves relayed recovery, not loopback.
    let relayed_ticket = incoming.worker_ticket(&"w".into(), Endpoint::Relayed).await.unwrap().read().unwrap();
    let relay_only = HubAddress { direct: Vec::new(), ..relayed_ticket.hub };
    assert!(relay_only.relay.is_some(), "relayed ticket must carry the relay URL");
    let relayed_worker = WorkerEndpoint::bind(&relay_only, None, None, WITHIN).await.unwrap();
    let relayed_conn = waiting::task::until_ok_async(WITHIN, || relayed_worker.dial()).await;
    let (mut send, mut recv) = relayed_conn.open_bi().await.unwrap();
    write_frame(&mut send, &Admission { secret: relayed_ticket.secret }).await.unwrap();
    let admitted: Outcome<Admitted> = timeout(WITHIN, read_frame(&mut recv)).await.unwrap().unwrap();
    assert!(matches!(admitted, Outcome::Response(_)));
    relayed_worker.close().await;

    endpoints.close().await;
    relay.shutdown().await.unwrap();
}
