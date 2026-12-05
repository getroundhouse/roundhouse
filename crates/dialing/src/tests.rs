use client_endpoint::{ClientEndpoint, ClientKey, DialError as ClientDialError, not_listed};

use super::*;

/// Any limit longer than a test takes, since none of these tests lets a connection go silent.
const SILENT_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

#[tokio::test]
async fn a_hub_endpoint_keeps_its_key_and_its_port() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");

    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let address = first.address().await;
    first.close().await;
    drop(first);
    let again = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap().address().await;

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
        .await;

    let ports: Vec<u16> = address.direct.iter().map(std::net::SocketAddr::port).collect();
    assert!(!ports.is_empty() && ports.iter().all(|port| LOOPBACK_PORTS.contains(*port)), "{ports:?}");
}

/// Here the endpoint that had the port still holds it.
#[tokio::test]
async fn a_loopback_endpoint_whose_port_was_taken_binds_another_of_its_range() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("endpoint.json");
    let first = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
    let kept = first.address().await.direct[0];

    let again = HubEndpoint::bind(&file, Relays::None, LOOPBACK_PORTS, None).await.unwrap().address().await;

    let port = again.direct[0].port();
    assert_ne!(port, kept.port());
    assert!(LOOPBACK_PORTS.contains(port), "{port}");
}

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
    let moved = worker.moved_to(&client_endpoint::address_file::read(&address_file).unwrap()).unwrap();
    let again = worker.moved_to(&client_endpoint::address_file::read(&address_file).unwrap()).unwrap();
    let (dialed, accepted) = tokio::join!(worker.dial(), async { next.accept().await.unwrap().await.unwrap() });

    assert!(matches!(refused, Err(DialError::OtherHub { .. })), "{refused:?}");
    assert!(moved, "the next hub is somewhere else");
    assert!(!again, "and it's there still");
    assert_eq!(remote_key(&dialed.unwrap()), ticket.key);
    assert_eq!(remote_key(&accepted), worker.key());
}

#[test]
fn a_range_of_no_ports_is_no_ports_to_bind() {
    assert!(Ports::new(20_000..20_000).is_none());
    let (start, end) = (20_001, 20_000);
    assert!(Ports::new(start..end).is_none(), "one that ends before it starts");
    assert!(Ports::new(20_000..20_001).is_some_and(|ports| ports.contains(20_000)));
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
    Clients { list: dir.join("list"), pairing: false }
}

async fn hub_admitting_clients(dir: &std::path::Path) -> HubEndpoint {
    let hub = HubEndpoint::bind(&dir.join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients_on(dir)))
        .await
        .unwrap();
    address_file::write(&dir.join("address.json"), &hub.address().await).unwrap();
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
    let dialed = client.dial(&dir.path().join("address.json")).await;
    let refused = match dialed {
        Err(e) => matches!(e, ClientDialError::NotListed),
        Ok(dialed) => tokio::time::timeout(std::time::Duration::from_secs(5), dialed.connection.closed())
            .await
            .is_ok_and(|closed| not_listed(&closed)),
    };
    let saw = tokio::time::timeout(std::time::Duration::from_secs(5), hub_saw.recv()).await;
    client.close().await;
    accepting.abort();

    assert!(refused, "the client was admitted");
    assert!(matches!(saw, Ok(Some(Err(_)))), "the hub got a connection from the client: {saw:?}");
}

#[tokio::test]
async fn a_client_finds_a_hub_that_moved_by_its_address_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = hub_admitting_clients(dir.path()).await;
    let moved_from = first.address().await.direct[0];
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    client_list::add(&dir.path().join("list"), &client.key(), "test").unwrap();
    // The next hub, with the same key, while the port it kept is held.
    let next = hub_admitting_clients(dir.path()).await;
    first.close().await;
    drop(first);
    let moved_to = next.address().await.direct[0];
    let address = dir.path().join("address.json");

    let (dialed, accepted) =
        tokio::join!(client.dial(&address), async { remote_key(&next.accept().await.unwrap().await.unwrap()) });

    assert_ne!(moved_to, moved_from);
    dialed.unwrap();
    assert_eq!(accepted, client.key());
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
    assert!(matches!(client_list::add(&list, "jkl", "two\nlines"), Err(DialError::ClientList { .. })));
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
    address_file::write(&dir.path().join("address.json"), &hub.address().await).unwrap();
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    let accepting = tokio::spawn(async move {
        while let Some(incoming) = hub.accept().await {
            let _ = incoming.await;
        }
    });

    let dialed = client.dial(&dir.path().join("address.json")).await;
    accepting.abort();

    let why = dialed.err().map_or_else(String::new, |e| e.to_string());
    assert!(why.contains("peer doesn't support any known protocol"), "{why}");
}

#[test]
fn a_client_key_is_kept_as_text_and_read_back() {
    let key = ClientKey::make();

    let again = ClientKey::from_text(&format!("{}\n", key.to_text())).unwrap();

    assert_eq!(again.public(), key.public());
    assert!(ClientKey::from_text("not a key").is_err());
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
