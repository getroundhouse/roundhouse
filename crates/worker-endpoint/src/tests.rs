use connection_iroh::remote_key;
use hub_endpoint::{HubEndpoint, LOOPBACK_PORTS, RelayUrls, Relays, address_file};

use super::*;

/// Any limit longer than a test takes, since none of these tests lets a connection go silent.
const SILENT_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

#[tokio::test]
async fn a_worker_dials_the_address_a_ticket_names_and_the_hub_sees_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let worker = WorkerEndpoint::bind(&hub.address().await, None, None, SILENT_WITHIN).await.unwrap();

    let (dialed, accepted) = tokio::join!(worker.dial(), async { hub.accept().await.unwrap().await.unwrap() });

    assert_eq!(remote_key(&dialed.unwrap()), hub.address().await.key);
    assert_eq!(remote_key(&accepted), worker.key());
}

#[tokio::test]
async fn a_worker_whose_hub_is_on_loopback_binds_only_to_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();

    let worker = WorkerEndpoint::bind(&hub.address().await, None, None, SILENT_WITHIN).await.unwrap();

    let bound = worker.endpoint.bound_sockets();
    assert!(!bound.is_empty() && bound.iter().all(|socket| socket.ip().is_loopback()), "{bound:?}");
}

#[tokio::test]
async fn a_worker_dials_where_the_address_file_says_its_hub_is_and_no_other_hub() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let ticket = first.address().await;
    let worker = WorkerEndpoint::bind(&ticket, None, None, SILENT_WITHIN).await.unwrap();
    // The next hub, with the same key, while the port it kept is held.
    let next = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    first.close().await;
    drop(first);
    let address_file = dir.path().join("address.json");
    address_file::write(&address_file, &next.address().await).unwrap();
    let other = HubEndpoint::bind(&dir.path().join("other.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();

    let refused = worker.moved_to(&other.address().await);
    let moved = worker.moved_to(&connection_iroh::address_file::read(&address_file).unwrap()).unwrap();
    let again = worker.moved_to(&connection_iroh::address_file::read(&address_file).unwrap()).unwrap();
    let (dialed, accepted) = tokio::join!(worker.dial(), async { next.accept().await.unwrap().await.unwrap() });

    assert!(matches!(refused, Err(DialError::OtherHub { .. })), "{refused:?}");
    assert!(moved, "the next hub is somewhere else");
    assert!(!again, "and it's there still");
    assert_eq!(remote_key(&dialed.unwrap()), ticket.key);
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

    let address = hub.address().await;
    // Only the key and relay, as a worker that can't reach the hub's own addresses has.
    let ticket = protocol::dialing::HubAddress { direct: Vec::new(), ..address.clone() };
    let worker = WorkerEndpoint::bind(&ticket, None, None, SILENT_WITHIN).await.unwrap();
    let (dialed, accepted) = tokio::join!(worker.dial(), async { hub.accept().await.unwrap().await.unwrap() });

    let named: Option<iroh::RelayUrl> = address.relay.map(|relay| relay.parse().unwrap());
    assert_eq!(named, Some(url.parse().unwrap()));
    assert_eq!(remote_key(&dialed.unwrap()), address.key);
    assert_eq!(remote_key(&accepted), worker.key());
}
