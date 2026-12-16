//! Workers can reconnect while client requests wait for recovery. Both use the same listening endpoint.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use client_endpoint::{ClientEndpoint, ClientKey};
use connection_iroh::{read_frame, write_frame};
use protocol::client::{ClientFrame, ClientRequest, ClientResponse, HubFrame, Outcome, ReplyOutcome};
use protocol::dialing::{Admission, Admitted, Ticket};
use protocol::model::InstanceId;
use protocol::paths::{AUTHORIZED_CLIENTS_FILE, LOOPBACK_WORKER_ADDRESS_FILE};
use tokio::time::timeout;
use worker_endpoint::WorkerEndpoint;

use super::{Endpoint, Incoming};
use crate::hub::tests::hub_in;

const WITHIN: Duration = Duration::from_secs(10);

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
    write_frame(&mut waiting.send, &ClientFrame { id: 1, request: ClientRequest::HubStatus }).await.unwrap();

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
    assert!(matches!(answer, HubFrame::Reply { id: 1, outcome: ReplyOutcome::Response(ClientResponse::HubStatus(_)) }));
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
    let next = hub.blocking(move |store| store.admit_worker(&ticket.secret, "another-worker")).await.unwrap();
    assert_eq!(next, Some(InstanceId::from("w")));
}
