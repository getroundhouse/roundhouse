use std::net::{Ipv4Addr, UdpSocket};

use connection_iroh::{Connection, TransportError, remote_key};
use hub_endpoint::{HubEndpoint, LOOPBACK_PORTS, RelayUrls, Relays, address_file};

use super::*;

/// Any limit longer than a test takes, since none of these tests lets a connection go silent.
const SILENT_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

async fn dial_and_accept(
    hub: &HubEndpoint,
    dial: impl std::future::Future<Output = Result<Connection, DialError>>,
) -> (Connection, Connection) {
    let accept = async {
        let incoming = hub.accept().await.ok_or_else(|| TransportError::Dial("hub endpoint closed".into()))?;
        incoming.await.map_err(|e| DialError::from(TransportError::Dial(e.to_string())))
    };
    tokio::time::timeout(SILENT_WITHIN, async { tokio::try_join!(dial, accept) })
        .await
        .expect("dial and accept timed out")
        .unwrap()
}

#[tokio::test]
async fn a_worker_dials_the_address_a_ticket_names_and_the_hub_sees_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), None, None, SILENT_WITHIN).await.unwrap();

    let (dialed, accepted) = dial_and_accept(&hub, worker.dial()).await;

    assert_eq!(remote_key(&dialed), hub.address().await.unwrap().key);
    assert_eq!(remote_key(&accepted), worker.key());
}

#[tokio::test]
async fn a_worker_whose_hub_is_on_loopback_binds_only_to_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();

    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), None, None, SILENT_WITHIN).await.unwrap();

    let bound = worker.bound_sockets();
    assert!(!bound.is_empty() && bound.iter().all(|socket| socket.ip().is_loopback()), "{bound:?}");
}

#[tokio::test]
async fn a_worker_rebinds_with_the_same_key_when_its_endpoint_stops() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), None, None, SILENT_WITHIN).await.unwrap();
    let first_key = worker.key();
    let (first_dial, first_accept) = dial_and_accept(&hub, worker.dial()).await;
    assert_eq!(remote_key(&first_dial), hub.address().await.unwrap().key);
    assert_eq!(remote_key(&first_accept), first_key);
    drop((first_dial, first_accept));

    worker.simulate_driver_stop().await;
    let (redialed, reaccepted) = dial_and_accept(&hub, worker.dial()).await;

    let bound = worker.bound_sockets();
    assert_eq!(worker.key(), first_key);
    assert_eq!(remote_key(&redialed), hub.address().await.unwrap().key);
    assert_eq!(remote_key(&reaccepted), first_key);
    assert!(!worker.is_inner_closed());
    assert!(!bound.is_empty() && bound.iter().all(|socket| socket.ip().is_loopback()), "{bound:?}");
    worker.close().await;
}

#[tokio::test]
async fn a_worker_v7_rebinds_with_the_same_key_when_its_endpoint_stops() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind_worker_v7(&dir.path().join("endpoint.json")).await.unwrap();
    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), None, None, SILENT_WITHIN).await.unwrap();
    let first_key = worker.key();
    let (first_dial, first_accept) = dial_and_accept(&hub, worker.dial_v7()).await;
    assert_eq!(remote_key(&first_accept), first_key);
    drop((first_dial, first_accept));

    worker.simulate_driver_stop().await;
    let (redialed, reaccepted) = dial_and_accept(&hub, worker.dial_v7()).await;

    assert_eq!(worker.key(), first_key);
    assert_eq!(remote_key(&redialed), hub.address().await.unwrap().key);
    assert_eq!(remote_key(&reaccepted), first_key);
    worker.close().await;
}

/// Picks a free UDP port below every OS ephemeral range (`32768+` on Linux, `49152+` on macOS/Windows) so ephemeral
/// sockets opened concurrently by other tests or processes don't steal it during rebind.
fn free_fixed_port() -> u16 {
    let start = 20_000 + u16::try_from(std::process::id() % 10_000).unwrap();
    for offset in 0..1000u16 {
        let port = start + offset;
        if let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)) {
            drop(socket);
            return port;
        }
    }
    panic!("no free non-ephemeral UDP port found");
}

#[tokio::test]
async fn a_fixed_port_worker_rebinds_on_the_same_port_when_its_endpoint_stops() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let port = free_fixed_port();
    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), Some(port), None, SILENT_WITHIN).await.unwrap();
    let first_key = worker.key();
    let (first_dial, first_accept) = dial_and_accept(&hub, worker.dial()).await;
    assert_eq!(remote_key(&first_accept), first_key);
    drop((first_dial, first_accept));

    worker.simulate_driver_stop().await;
    let (redialed, reaccepted) = dial_and_accept(&hub, worker.dial()).await;

    let bound = worker.bound_sockets();
    assert_eq!(worker.key(), first_key);
    assert_eq!(remote_key(&redialed), hub.address().await.unwrap().key);
    assert_eq!(remote_key(&reaccepted), first_key);
    assert!(bound.iter().any(|socket| socket.port() == port), "{bound:?}");
    worker.close().await;
}

#[tokio::test]
async fn a_worker_does_not_rebind_after_close() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let worker = WorkerEndpoint::bind(&hub.address().await.unwrap(), None, None, SILENT_WITHIN).await.unwrap();

    worker.close().await;
    let failed = worker.dial().await;

    assert!(matches!(failed, Err(DialError::Transport(TransportError::Dial(_)))), "{failed:?}");
    assert!(worker.is_inner_closed());
}

#[tokio::test]
async fn a_worker_dials_where_the_address_file_says_its_hub_is_and_no_other_hub() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let ticket = first.address().await.unwrap();
    let worker = WorkerEndpoint::bind(&ticket, None, None, SILENT_WITHIN).await.unwrap();
    // The next hub, with the same key, while the port it kept is held.
    let next = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    first.close().await;
    drop(first);
    let address_file = dir.path().join("address.json");
    address_file::write(&address_file, &next.address().await.unwrap()).unwrap();
    let other = HubEndpoint::bind(&dir.path().join("other.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();

    let refused = worker.moved_to(&other.address().await.unwrap());
    let moved = worker.moved_to(&connection_iroh::address_file::read(&address_file).unwrap()).unwrap();
    let again = worker.moved_to(&connection_iroh::address_file::read(&address_file).unwrap()).unwrap();
    let (dialed, accepted) = dial_and_accept(&next, worker.dial()).await;

    assert!(matches!(refused, Err(DialError::OtherHub { .. })), "{refused:?}");
    assert!(moved, "the next hub is somewhere else");
    assert!(!again, "and it's there still");
    assert_eq!(remote_key(&dialed), ticket.key);
    assert_eq!(remote_key(&accepted), worker.key());
}

#[tokio::test]
async fn a_worker_reaches_its_hub_through_the_relay_the_hub_names() {
    let mut config = iroh_relay::server::ServerConfig::default();
    config.relay = Some(iroh_relay::server::RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
    let relay = iroh_relay::server::Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let relays = Relays::Named(RelayUrls::parse(&url).unwrap());
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), relays, LOOPBACK_PORTS, None).await.unwrap();

    let address = hub.address().await.unwrap();
    // Only the key and relay, as a worker that can't reach the hub's own addresses has.
    let ticket = protocol::dialing::HubAddress { direct: Vec::new(), ..address.clone() };
    let worker = WorkerEndpoint::bind(&ticket, None, None, SILENT_WITHIN).await.unwrap();
    let (dialed, accepted) = dial_and_accept(&hub, worker.dial()).await;

    let named: Option<connection_iroh::RelayUrl> = address.relay.map(|relay| relay.parse().unwrap());
    assert_eq!(named, Some(url.parse().unwrap()));
    assert_eq!(remote_key(&dialed), address.key);
    assert_eq!(remote_key(&accepted), worker.key());
}
