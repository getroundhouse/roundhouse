use client_endpoint::{ClientEndpoint, ClientKey, DialError as ClientDialError, not_listed};
use connection_iroh::remote_key;

use super::*;

#[tokio::test]
async fn every_network_socket_listens_on_the_announced_port_even_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    let relays = Relays::Named(RelayUrls::parse("http://127.0.0.1:1").unwrap());
    let clients = clients_on(dir.path());
    let bind = || HubEndpoint::bind(&file, relays.clone(), LOOPBACK_PORTS, Some(&clients));
    let first = bind().await.unwrap();
    let check = |hub: &HubEndpoint| {
        let port = hub.announcement_port().unwrap().get();
        let sockets = hub.listener.current_endpoint().unwrap().bound_sockets();
        assert!(sockets.iter().any(std::net::SocketAddr::is_ipv4));
        if std::net::UdpSocket::bind("[::]:0").is_ok() {
            assert!(sockets.iter().any(std::net::SocketAddr::is_ipv6), "{sockets:?}");
        }
        assert!(sockets.iter().all(|socket| socket.port() == port), "{sockets:?}");
        port
    };
    let port = check(&first);
    first.close().await;
    drop(first);
    let restarted = bind().await.unwrap();
    assert_eq!(check(&restarted), port);
    restarted.close().await;
}

#[tokio::test]
async fn an_ipv6_port_conflict_moves_both_listeners_to_another_port() {
    let Ok(taken) = std::net::UdpSocket::bind("[::1]:0") else { return };
    let port = taken.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    key_file::write(&file, &connection_iroh::SecretKey::generate(), Some(port)).unwrap();
    let relays = Relays::Named(RelayUrls::parse("http://127.0.0.1:1").unwrap());
    let hub = HubEndpoint::bind(&file, relays, LOOPBACK_PORTS, Some(&clients_on(dir.path()))).await.unwrap();
    let next = hub.announcement_port().unwrap().get();
    assert_ne!(next, port);
    let sockets = hub.listener.current_endpoint().unwrap().bound_sockets();
    assert!(sockets.iter().any(std::net::SocketAddr::is_ipv6));
    assert!(sockets.iter().all(|socket| socket.port() == next), "{sockets:?}");
    assert_eq!(key_file::read_or_make(&file).unwrap().1, Some(next));
    hub.close().await;
}

#[tokio::test]
async fn a_hub_endpoint_keeps_its_key_and_its_port() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");

    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let address = first.address().await.unwrap();
    first.close().await;
    drop(first);
    let again = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap().address().await.unwrap();

    assert_eq!(again, address);
    assert!(address.relay.is_none(), "{address:?}");
    assert!(address.direct.iter().all(|addr| addr.ip().is_loopback()) && !address.direct.is_empty(), "{address:?}");
}

#[tokio::test]
async fn a_loopback_endpoint_binds_a_port_the_system_gives_no_ephemeral_socket() {
    let dir = tempfile::tempdir().unwrap();

    let address = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None)
        .await
        .unwrap()
        .address()
        .await
        .unwrap();

    let ports: Vec<u16> = address.direct.iter().map(std::net::SocketAddr::port).collect();
    assert!(!ports.is_empty() && ports.iter().all(|port| LOOPBACK_PORTS.contains(*port)), "{ports:?}");
}

/// Here the endpoint that had the port still holds it.
#[tokio::test]
async fn a_loopback_endpoint_whose_port_was_taken_binds_another_of_its_range() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let kept = first.address().await.unwrap().direct[0];

    let again = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap().address().await.unwrap();

    let port = again.direct[0].port();
    assert_ne!(port, kept.port());
    assert!(LOOPBACK_PORTS.contains(port), "{port}");
}

#[test]
fn a_range_of_no_ports_is_no_ports_to_bind() {
    assert!(Ports::new(20_000..20_000).is_none());
    let (start, end) = (20_001, 20_000);
    assert!(Ports::new(start..end).is_none(), "one that ends before it starts");
    assert!(Ports::new(20_000..20_001).is_some_and(|ports| ports.contains(20_000)));
}

#[test]
fn the_relays_a_hub_is_told_are_urls_of_relays_or_none() {
    let env = |value: &'static str| move |name: &str| (name == protocol::paths::ENV_RELAYS).then(|| value.to_owned());
    let urls = |value: &str| RelayUrls::parse(value).unwrap();

    assert_eq!(Relays::from_env(|_| None, Relays::Roundhouse), Ok(Relays::Roundhouse));
    assert_eq!(Relays::from_env(env(" "), Relays::None), Ok(Relays::None));
    assert_eq!(
        Relays::from_env(env("https://relay.example, http://127.0.0.1:3340"), Relays::Roundhouse),
        Ok(Relays::Named(urls("https://relay.example,http://127.0.0.1:3340")))
    );
    for not_a_relay in ["relay.example", "ftp://relay.example", "file:///relay", "https://relay.example,nope"] {
        let read = Relays::from_env(env(not_a_relay), Relays::Roundhouse);
        assert!(matches!(read, Err(RelaysError::NotARelay { .. })), "{not_a_relay}: {read:?}");
    }
    assert_eq!(Relays::from_env(env(", ,"), Relays::Roundhouse), Err(RelaysError::None));
}

#[test]
fn roundhouses_relays_are_https_urls_of_relays() {
    assert!(matches!(Relays::Roundhouse.urls(), Ok(Some(_))));
    for url in relays::ROUNDHOUSE_RELAYS.split(',') {
        assert!(url.trim().starts_with("https://"), "{url}");
    }
}

fn clients_on(dir: &std::path::Path) -> Clients {
    Clients { protocols: protocol::dialing::ClientProtocol::SUPPORTED, list: dir.join("list"), pairing: false }
}

async fn hub_admitting_clients(dir: &std::path::Path) -> HubEndpoint {
    let hub = HubEndpoint::bind(&dir.join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients_on(dir)))
        .await
        .unwrap();
    address_file::write(&dir.join("address.json"), &hub.address().await.unwrap()).unwrap();
    hub
}

#[tokio::test]
async fn a_listed_client_dials_the_hub_and_the_hub_sees_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_admitting_clients(dir.path()).await;
    let address = dir.path().join("address.json");
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    client_list::add(&dir.path().join("list"), &client.key(), "test").unwrap();

    let hub_side = tokio::spawn(async move {
        let connection = hub.accept().await.unwrap().await.unwrap();
        let (mut send, mut recv) = connection.accept_bi().await.unwrap();
        let said = recv.read_to_end(100).await.unwrap();
        send.write_all(&said).await.unwrap();
        send.finish().unwrap();
        connection.closed().await;
        (remote_key(&connection), connection.alpn().to_vec())
    });
    let dialed = client.dial(&address).await;
    let mut dialed = dialed.unwrap();
    dialed.send.write_all(b"hello").await.unwrap();
    dialed.send.finish().unwrap();
    let echoed = dialed.recv.read_to_end(100).await.unwrap();
    dialed.connection.close(0u32.into(), b"done");
    let (key, alpn) = hub_side.await.unwrap();

    assert_eq!(echoed, b"hello");
    assert_eq!(key, client.key());
    assert_eq!(alpn, protocol::dialing::CLIENT_ALPN);
}

#[tokio::test]
async fn a_client_that_isnt_listed_is_refused_before_it_opens_a_stream() {
    use client_endpoint::{Offer, Selected};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_admitting_clients(dir.path()).await;
    // So the list is there, and the refusal isn't for a missing one.
    let other = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    client_list::add(&dir.path().join("list"), &other.key(), "other").unwrap();
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();

    let (seen, mut hub_saw) = tokio::sync::mpsc::unbounded_channel();
    let accepting = tokio::spawn(async move {
        while let Some(incoming) = hub.accept().await {
            let admitted = incoming.await.map(|connection| remote_key(&connection)).map_err(|e| e.to_string());
            let _ = seen.send(admitted);
        }
    });
    let address = dir.path().join("address.json");
    for offer in [None, Some(Offer::Application), Some(Offer::Control)] {
        let dialed = match offer {
            None => client.dial(&address).await.map(Selected::Client),
            Some(offer) => client.negotiate(&address, offer).await.map(|dial| dial.into_parts().0),
        };
        let refused = match dialed {
            Err(e) => matches!(e, ClientDialError::NotListed),
            Ok(dialed) => not_listed(
                &waiting::task::for_signal("unlisted connection to close", dialed.connection().closed()).await,
            ),
        };
        let saw = waiting::task::for_signal("hub to report refusal", hub_saw.recv()).await;
        assert!(refused, "the client was admitted");
        assert!(matches!(saw, Some(Err(_))), "the hub got a connection from the client: {saw:?}");
    }
    client.close().await;
    accepting.abort();
}

#[tokio::test]
async fn a_client_finds_a_hub_that_moved_by_its_address_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = hub_admitting_clients(dir.path()).await;
    let moved_from = first.address().await.unwrap().direct[0];
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    client_list::add(&dir.path().join("list"), &client.key(), "test").unwrap();
    // The next hub, with the same key, while the port it kept is held.
    let next = hub_admitting_clients(dir.path()).await;
    first.close().await;
    drop(first);
    let moved_to = next.address().await.unwrap().direct[0];
    let address = dir.path().join("address.json");

    let (dialed, accepted) =
        tokio::join!(client.dial(&address), async { remote_key(&next.accept().await.unwrap().await.unwrap()) });

    assert_ne!(moved_to, moved_from);
    dialed.unwrap();
    assert_eq!(accepted, client.key());
}

#[tokio::test]
async fn a_closing_hubs_address_file_is_gone_before_its_clients_connections_are() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_admitting_clients(dir.path()).await;
    let address = dir.path().join("address.json");
    hub.write_address_to(address.clone()).await.unwrap();
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    client_list::add(&dir.path().join("list"), &client.key(), "test").unwrap();
    let (dialed, _accepted) = tokio::join!(client.dial(&address), async { hub.accept().await.unwrap().await.unwrap() });
    let connection = dialed.unwrap().connection;

    let ((), left_behind) = tokio::join!(hub.close(), async {
        waiting::task::for_signal("the client's connection to close", connection.closed()).await;
        address.exists()
    });

    assert!(!left_behind, "a client that dials again would dial an endpoint that's closed");
}

#[test]
fn listing_a_client_doesnt_recreate_a_missing_hub_directory() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");

    let result = client_list::add(&home.join("list"), "abc", "desktop");

    assert!(matches!(result, Err(EndpointError::ClientList { .. })));
    assert!(!home.exists());
}

#[test]
fn a_client_is_listed_once_by_its_key_and_name() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("list");

    client_list::add(&list, "abc", "desktop").unwrap();
    client_list::add(&list, "abc", "desktop").unwrap();
    client_list::add(&list, "def", "cli").unwrap();

    client_list::add(&list, "ghi", "Ada’s iPhone").unwrap();

    assert_eq!(std::fs::read_to_string(&list).unwrap(), "abc desktop\ndef cli\nghi Ada’s iPhone\n");
    assert!(matches!(client_list::add(&list, "jkl", "two\nlines"), Err(EndpointError::ClientList { .. })));
    assert_eq!(client_list::name_of(&list, "ghi").unwrap().as_deref(), Some("Ada’s iPhone"));
    assert!(client_list::remove(&list, "def").unwrap());
    assert!(!client_list::remove(&list, "def").unwrap());
    let kept: Vec<_> = client_list::read(&list).unwrap().into_iter().map(|listed| listed.key).collect();
    assert_eq!(kept, ["abc", "ghi"]);
}

/// A hub given no list of clients stands for a build from before clients dialed it.
#[tokio::test]
async fn a_hub_that_speaks_no_client_protocol_is_found_out_in_the_handshake() {
    let dir = tempfile::tempdir().unwrap();
    let hub = HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    address_file::write(&dir.path().join("address.json"), &hub.address().await.unwrap()).unwrap();
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    let accepting = tokio::spawn(async move {
        while let Some(incoming) = hub.accept().await {
            let _ = incoming.await;
        }
    });

    let dialed = client.dial(&dir.path().join("address.json")).await;
    accepting.abort();

    assert!(matches!(dialed, Err(ClientDialError::NoSharedProtocol)), "{:?}", dialed.err());
}

#[test]
fn listing_a_key_again_renames_it_in_place_and_leaves_the_rest_of_the_list_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("list");
    client_list::add(&list, "first", "One").unwrap();
    client_list::add(&list, "second", "Two").unwrap();
    client_list::add(&list, "third", "Three").unwrap();

    client_list::set_name(&list, "second", "Two, renamed").unwrap();
    client_list::set_name(&list, "fourth", "Four").unwrap();

    let listed: Vec<_> = client_list::read(&list).unwrap().into_iter().map(|c| (c.key, c.name)).collect();
    let expected = [("first", "One"), ("second", "Two, renamed"), ("third", "Three"), ("fourth", "Four")];
    assert_eq!(listed, expected.map(|(key, name)| (key.to_string(), name.to_string())));
    assert!(client_list::set_name(&list, "fifth", "two\nlines").is_err());
}

#[tokio::test]
async fn application_selects_seven_and_raw_control_keeps_its_negotiation() {
    use client_endpoint::Offer::{Application, Control};
    use protocol::dialing::ClientProtocol::{self, Legacy, V6, V7};

    for (protocols, offer, expected) in [
        (ClientProtocol::SUPPORTED, Application, V7),
        (ClientProtocol::SUPPORTED, Control, V6),
        (&[V6, Legacy], Control, V6),
        (&[Legacy], Control, Legacy),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let address = dir.path().join("address.json");
        let clients = Clients { protocols, ..clients_on(dir.path()) };
        let hub =
            HubEndpoint::bind(&dir.path().join("key"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        address_file::write(&address, &hub.address().await.unwrap()).unwrap();
        let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
        client_list::add(&clients.list, &client.key(), "test").unwrap();
        let (result, peer) =
            tokio::join!(client.negotiate(&address, offer), async { hub.accept().await.unwrap().await.unwrap() });
        let dialed = result.unwrap();
        assert_eq!(dialed.connection().alpn(), expected.alpn());
        assert_eq!(peer.alpn(), expected.alpn());
        assert_eq!(remote_key(&peer), client.key());
        client.close().await;
        hub.close().await;
    }
}
