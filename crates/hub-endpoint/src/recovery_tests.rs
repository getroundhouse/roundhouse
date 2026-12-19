use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::{Duration, Instant};

use client_endpoint::{ClientEndpoint, ClientKey, DialError as ClientDialError, not_listed};
use connection_iroh::nearby::{DiscoveryKey, PairedKeys};
use connection_iroh::{EndpointId, SecretKey};
use protocol::dialing::ClientProtocol;
use tokio::sync::{mpsc, oneshot, watch};

use crate::announcements::Publisher;
use crate::{Clients, EndpointError, HubEndpoint, LOOPBACK_PORTS, RelayUrls, Relays, client_list, key_file};

const WITHIN: Duration = Duration::from_secs(5);

struct SignalOnDrop(Option<oneshot::Sender<()>>);

impl Drop for SignalOnDrop {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

#[tokio::test]
async fn a_hub_endpoint_recovers_proactively_preserving_key_admission_and_address_file() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join("authorized-clients");
    let listed_key = ClientKey::make();
    let unlisted_key = ClientKey::make();
    client_list::add(&list, &listed_key.public(), "desktop").unwrap();
    let clients = Clients { protocols: &[ClientProtocol::Legacy], list, pairing: false };
    let hub = Arc::new(
        HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients))
            .await
            .unwrap(),
    );
    let address_path = dir.path().join("address.json");
    hub.write_address_to(address_path.clone()).await.unwrap();
    let initial_address = hub.address().await.unwrap();
    assert_eq!(connection_iroh::address_file::read(&address_path).unwrap(), initial_address);

    let accepting = {
        let hub = hub.clone();
        tokio::spawn(async move {
            while let Some(incoming) = hub.accept().await {
                tokio::spawn(async move {
                    let _ = incoming.await;
                });
            }
        })
    };

    let before = hub.listener.current_endpoint().unwrap();
    hub.simulate_driver_stop().await;
    tokio::time::timeout(WITHIN, async {
        loop {
            if let Some(now) = hub.listener.current_endpoint()
                && !now.same_instance(&before)
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("hub endpoint did not rebind after driver stop");

    let after = hub.address().await.unwrap();
    assert_eq!(after.key, initial_address.key);
    assert_eq!(connection_iroh::address_file::read(&address_path).unwrap(), after);

    let listed = ClientEndpoint::bind(&listed_key).await.unwrap();
    let dialed = tokio::time::timeout(WITHIN, listed.dial(&address_path)).await.unwrap().unwrap();
    drop(dialed);
    listed.close().await;

    let unlisted = ClientEndpoint::bind(&unlisted_key).await.unwrap();
    let refused = match tokio::time::timeout(WITHIN, unlisted.dial(&address_path)).await.unwrap() {
        Err(error) => matches!(error, ClientDialError::NotListed),
        Ok(dialed) => {
            tokio::time::timeout(WITHIN, dialed.connection.closed()).await.is_ok_and(|closed| not_listed(&closed))
        }
    };
    assert!(refused, "unlisted client must stay refused");
    unlisted.close().await;

    hub.close().await;
    tokio::time::timeout(WITHIN, accepting).await.expect("accept loop did not stop after close").unwrap();
}

#[tokio::test]
async fn a_relayed_hub_endpoint_restarts_announcement_when_rebound_without_waiting_on_relay_online() {
    let dir = tempfile::tempdir().unwrap();
    // Unreachable relay proves rebound restarts LAN discovery promptly instead of waiting 5s for relay online().
    let relays = Relays::Named(RelayUrls::parse("http://127.0.0.1:1").unwrap());
    let hub =
        Arc::new(HubEndpoint::bind(&dir.path().join("endpoint.json"), relays, LOOPBACK_PORTS, None).await.unwrap());
    let device: EndpointId = SecretKey::generate().public();
    let mut paired = PairedKeys::new();
    paired.insert(device, DiscoveryKey::from_bytes([9; 32]));
    let (_tx, rx) = watch::channel(paired.clone());

    let (started_tx, mut started_rx) = mpsc::unbounded_channel::<(NonZeroU16, usize, bool, oneshot::Receiver<()>)>();
    let publisher: Publisher = Arc::new(move |port, keys| {
        let started_tx = started_tx.clone();
        Box::pin(async move {
            let (drop_tx, drop_rx) = oneshot::channel();
            let _guard = SignalOnDrop(Some(drop_tx));
            let snapshot = keys.borrow().clone();
            let has_device = snapshot.get(&device).is_some_and(|k| k.as_bytes() == &[9; 32]);
            let _ = started_tx.send((port, snapshot.len(), has_device, drop_rx));
            std::future::pending::<std::io::Result<()>>().await
        })
    });
    hub.announce_with(rx, publisher);

    let (first_port, first_len, first_has_device, first_dropped) =
        tokio::time::timeout(WITHIN, started_rx.recv()).await.expect("initial publish timed out").unwrap();
    assert_eq!(first_port, hub.announcement_port().unwrap());
    assert_eq!(first_len, 1);
    assert!(first_has_device);

    let accepting = {
        let hub = hub.clone();
        tokio::spawn(async move { while hub.accept().await.is_some() {} })
    };

    // Force a new port so the test observes the replacement port being published rather than a stale one.
    *hub.listener.binder().last_port.lock() = None;
    let started = Instant::now();
    hub.simulate_driver_stop().await;

    tokio::time::timeout(Duration::from_secs(2), first_dropped)
        .await
        .expect("old announcement was not cancelled on driver stop")
        .unwrap();
    let (second_port, second_len, second_has_device, second_dropped) =
        tokio::time::timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .expect("replacement announcement did not start promptly without waiting for relay online")
            .unwrap();
    assert!(started.elapsed() < Duration::from_secs(3), "rebound stalled waiting on unreachable relay");
    assert_eq!(second_port, hub.announcement_port().unwrap());
    assert_eq!(second_len, 1);
    assert!(second_has_device);

    hub.close().await;
    tokio::time::timeout(WITHIN, second_dropped)
        .await
        .expect("replacement announcement was not cancelled on close")
        .unwrap();
    tokio::time::timeout(WITHIN, accepting).await.expect("accept loop did not stop after close").unwrap();
}

#[tokio::test]
async fn prolonged_rebind_failures_bound_address_reads_and_preserve_last_port_until_written() {
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("endpoint.json");
    let hub = Arc::new(HubEndpoint::bind(&key_path, Relays::None, LOOPBACK_PORTS, None).await.unwrap());
    let initial = hub.address().await.unwrap();

    // Replace the key file with a directory so every rebind fails at `key_file::write` without waiting on kept-port
    // retries, then clear `last_port` so `bind_another` always attempts to persist the newly bound port.
    std::fs::remove_file(&key_path).unwrap();
    std::fs::create_dir(&key_path).unwrap();
    *hub.listener.binder().last_port.lock() = None;

    let accepting = {
        let hub = hub.clone();
        tokio::spawn(async move { while hub.accept().await.is_some() {} })
    };

    hub.simulate_driver_stop().await;

    let started = Instant::now();
    let unavailable = hub.address_within(Duration::from_millis(80)).await;
    assert!(matches!(unavailable, Err(EndpointError::Unavailable(_))), "{unavailable:?}");
    assert!(started.elapsed() < Duration::from_secs(1), "address_within hung during failed rebinds");
    assert!(hub.listener.binder().last_port.lock().is_none(), "last_port mutated despite failed key_file::write");

    std::fs::remove_dir(&key_path).unwrap();
    let recovered = tokio::time::timeout(WITHIN, hub.address()).await.unwrap().unwrap();
    assert_eq!(recovered.key, initial.key);
    assert!(!recovered.direct.is_empty());
    let persisted = key_file::read_or_make(&key_path).unwrap().1;
    assert_eq!(*hub.listener.binder().last_port.lock(), persisted);
    assert_eq!(persisted, Some(recovered.direct[0].port()));

    hub.close().await;
    assert!(matches!(hub.address().await, Err(EndpointError::Unavailable(_))));
    tokio::time::timeout(WITHIN, accepting).await.expect("accept loop did not stop after close").unwrap();
}
