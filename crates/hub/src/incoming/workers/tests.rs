use std::sync::Arc;
use std::time::Duration;

use connection_iroh::Connection;
use hub_endpoint::Relays;
use protocol::client::{ErrorCode, Outcome};
use protocol::dialing::{Admission, Admitted, HubAddress, Ticket};
use protocol::model::{InstanceId, ProviderName};
use tokio::io::{AsyncBufReadExt, BufReader};
use worker_endpoint::WorkerEndpoint;

use super::*;
use crate::incoming::{Endpoint, EndpointPorts, Endpoints, Incoming};
use crate::store::tests::store_with_session;

/// Any limit longer than a test takes, since none of these tests lets a connection go silent.
const SILENT_WITHIN: Duration = Duration::from_secs(3);

const WITHIN: Duration = waiting::LIMIT;

/// Bind loopback before the worker dials. No client service has started yet.
async fn listening(dir: &std::path::Path) -> (Arc<Endpoints>, Incoming) {
    let (endpoints, incoming) = over(dir, Relays::None);
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    (endpoints, incoming)
}

fn over(dir: &std::path::Path, relays: Relays) -> (Arc<Endpoints>, Incoming) {
    let store = Arc::new(store_with_session(dir));
    let endpoints = Arc::new(Endpoints::new(dir, &dir.join("clients"), relays, EndpointPorts::PRODUCT, store));
    let incoming = Incoming::Network(Arc::clone(&endpoints));
    (endpoints, incoming)
}

async fn dial_as(worker: &WorkerEndpoint, ticket: &Ticket) -> (Connection, Outcome<Admitted>) {
    let connection = worker.dial().await.unwrap();
    let (mut send, recv) = connection.open_bi().await.unwrap();
    let admission = Admission { secret: ticket.secret.clone() };
    send.write_all(&protocol::frame::encode(&admission).unwrap()).await.unwrap();
    let mut line = String::new();
    BufReader::new(recv).read_line(&mut line).await.unwrap();
    (connection, protocol::frame::decode(line.as_bytes()).unwrap())
}

fn admitted_as(outcome: Outcome<Admitted>) -> InstanceId {
    let Outcome::Response(Admitted { instance_id }) = outcome else { panic!("refused: {outcome:?}") };
    instance_id
}

#[tokio::test]
async fn a_ticket_admits_one_worker_once_and_that_worker_again_by_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let (_endpoints, incoming) = listening(dir.path()).await;
    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let worker = WorkerEndpoint::bind(&ticket.hub, None, None, SILENT_WITHIN).await.unwrap();
    let another = WorkerEndpoint::bind(&ticket.hub, None, None, SILENT_WITHIN).await.unwrap();

    let (_first, first) = dial_as(&worker, &ticket).await;
    let arrived = incoming.workers().take(&"w".into(), WITHIN).await.unwrap();
    let (_refused, reused) = dial_as(&another, &ticket).await;
    let (_again, again) = dial_as(&worker, &ticket).await;

    assert_eq!(admitted_as(first), InstanceId::from("w"));
    assert_eq!(arrived.instance_id, InstanceId::from("w"));
    let Outcome::Error(refusal) = reused else { panic!("a used ticket admitted another worker") };
    assert_eq!(refusal.code, ErrorCode::Unauthorized);
    assert_eq!(admitted_as(again), InstanceId::from("w"), "known by its key");
    assert!(
        incoming.workers().take(&"w".into(), WITHIN).await.is_some(),
        "and its connection is the instance's from then on"
    );
}

/// The worker's timer can say the connection dropped before the hub's does.
#[tokio::test]
async fn a_worker_dialing_again_is_heard_while_the_connection_it_left_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let (_endpoints, incoming) = listening(dir.path()).await;
    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let worker = WorkerEndpoint::bind(&ticket.hub, None, None, SILENT_WITHIN).await.unwrap();
    let (_first, first) = dial_as(&worker, &ticket).await;
    admitted_as(first);
    let _taken = incoming.workers().take(&"w".into(), WITHIN).await.unwrap();
    let id = InstanceId::from("w");

    let heard_before = {
        let mut before = std::pin::pin!(incoming.workers().dialed_again(&id));
        before.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_ready()
    };
    let (_again, again) = dial_as(&worker, &ticket).await;
    admitted_as(again);
    waiting::task::for_signal("worker dialing again was not heard", incoming.workers().dialed_again(&id)).await;

    assert!(!heard_before, "one connection is no sign of another");
}

/// The older ticket admits nothing, so one handed to a provider that didn't use it is no use to anyone else.
#[tokio::test]
async fn a_newer_ticket_for_an_instance_leaves_the_one_before_admitting_none() {
    let dir = tempfile::tempdir().unwrap();
    let (_endpoints, incoming) = listening(dir.path()).await;
    let older = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let newer = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let worker = WorkerEndpoint::bind(&older.hub, None, None, SILENT_WITHIN).await.unwrap();

    let (_, with_older) = dial_as(&worker, &older).await;
    let (_, with_newer) = dial_as(&worker, &newer).await;

    assert!(matches!(with_older, Outcome::Error(_)), "{with_older:?}");
    assert_eq!(admitted_as(with_newer), InstanceId::from("w"));
}

#[tokio::test]
async fn an_instance_the_hub_has_no_record_of_gets_no_ticket() {
    let dir = tempfile::tempdir().unwrap();
    let (_endpoints, incoming) = listening(dir.path()).await;

    let ticket = incoming.worker_ticket(&"elsewhere".into(), Endpoint::Loopback).await;

    assert_eq!(ticket.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_hub_knows_which_providers_workers_dial_it_from_its_instances_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(store_with_session(dir.path()));
    let endpoints =
        Endpoints::new(dir.path(), &dir.path().join("clients"), Relays::None, EndpointPorts::PRODUCT, store.clone());
    let incoming = Incoming::Network(Arc::new(endpoints));

    let before = store.providers_with_dialing_workers().unwrap();
    incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap();

    assert!(before.is_empty());
    assert_eq!(store.providers_with_dialing_workers().unwrap(), [ProviderName::from(ProviderName::LOCAL)]);
    assert!(store.instance_dials(&"w".into()).unwrap());
}

/// No relay, no port mapping and no address lookup, even where the endpoint for other machines' workers would use
/// Roundhouse's relays.
#[tokio::test]
async fn a_ticket_for_a_worker_on_the_hubs_machine_names_loopback_alone_and_no_relay() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoints, incoming) = over(dir.path(), Relays::Roundhouse);

    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();

    assert!(ticket.hub.relay.is_none(), "{:?}", ticket.hub);
    assert!(!ticket.hub.direct.is_empty(), "{:?}", ticket.hub);
    assert!(ticket.hub.direct.iter().all(|addr| addr.ip().is_loopback()), "{:?}", ticket.hub);
    assert!(endpoints.is_bound(Endpoint::Loopback));
    assert!(!endpoints.is_bound(Endpoint::Relayed), "nothing but loopback was bound");
    let written = connection_iroh::address_file::read(&dir.path().join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE));
    assert_eq!(written.unwrap(), ticket.hub, "where a local worker finds it once a incoming has failed");
}

#[tokio::test]
async fn either_endpoint_admits_a_worker_by_a_ticket_the_other_made() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoints, incoming) = listening(dir.path()).await;
    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();
    let relayed = endpoints.listen(Endpoint::Relayed).await.unwrap().address().await.unwrap();
    let worker = WorkerEndpoint::bind(&relayed, None, None, SILENT_WITHIN).await.unwrap();

    let (_connection, outcome) = dial_as(&worker, &Ticket { hub: relayed, ..ticket }).await;

    assert_eq!(admitted_as(outcome), InstanceId::from("w"));
    assert!(incoming.workers().take(&"w".into(), WITHIN).await.is_some());
}

fn in_memory(dir: &std::path::Path) -> (Incoming, InMemoryDial, HubAddress) {
    let at = HubAddress { key: "the-hubs-key".into(), relay: None, direct: Vec::new() };
    let arriving = InMemoryDial::new(at.clone());
    (Incoming::in_memory(Arc::new(store_with_session(dir)), arriving.clone()), arriving, at)
}

#[tokio::test]
async fn an_in_memory_dials_tickets_say_the_hub_is_where_whoever_made_it_said() {
    let dir = tempfile::tempdir().unwrap();
    let (incoming, _, at) = in_memory(dir.path());

    let ticket = incoming.worker_ticket(&"w".into(), Endpoint::Loopback).await.unwrap().read().unwrap();

    assert_eq!(ticket.hub, at);
}

/// As one that dials is refused, so a stopping hub links no worker it didn't have.
#[tokio::test]
async fn a_worker_that_arrives_in_memory_once_the_hub_has_begun_to_stop_is_told_to_stop() {
    let dir = tempfile::tempdir().unwrap();
    let (incoming, arriving, _) = in_memory(dir.path());
    let (before, _ended) = arriving.arrive("w".into(), tokio::io::duplex(64).0);
    assert!(!*before.borrow());
    assert!(incoming.workers().take(&"w".into(), WITHIN).await.is_some());

    incoming.refuse_more();
    let (after, _ended) = arriving.arrive("w".into(), tokio::io::duplex(64).0);

    assert!(*after.borrow());
    assert!(incoming.workers().take(&"w".into(), Duration::ZERO).await.is_none());
}
