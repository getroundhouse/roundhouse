use std::sync::Arc;

use client_core::ClientError;
use client_dial::{PairedHub, connect_v7};
use client_endpoint::{ClientKey, DiscoveryKey, DiscoveryKeys, DiscoveryUnavailable, Route};
use parking_lot::Mutex;
use protocol::client::hub::{HubClient, Nearby};
use protocol::client::v7::ClientToHub;
use protocol::dialing::ClientProtocol;
use protocol::model::HubKey;

use super::client_seven::{Listener, WITHIN};
use crate::hub::tests::hub_in;

#[derive(Default)]
struct Credentials {
    key: Mutex<Option<DiscoveryKey>>,
    refuse_write: Option<Mutex<std::sync::mpsc::Receiver<()>>>,
}

impl DiscoveryKeys for Credentials {
    fn read(&self, _: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
        Ok(self.key.lock().clone())
    }

    fn set(&self, _: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        if let Some(wait) = &self.refuse_write {
            wait.lock().recv_timeout(WITHIN).unwrap();
            return Err(DiscoveryUnavailable("the store refused the write".into()));
        }
        *self.key.lock() = key.cloned();
        Ok(())
    }
}

async fn connect(hub: &PairedHub, key: &ClientKey) -> client_core::Result<Nearby> {
    let session = connect_v7(hub, key, Route::Any)?;
    let client = HubClient::new(session.rpc.client::<ClientToHub>()?);
    let (status, result) = tokio::join!(client.status().snapshot(), session.nearby);
    status.unwrap();
    result.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paired_device_can_ask_for_methods_then_enroll_and_repair_missing_or_mismatched_keys() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let device = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &device).await;
    let paired = listener.paired();
    let file = dir.path().join("discovery").join(device.public());
    let methods = Nearby { shared_network: true, peer_to_peer_wifi: false, enrolled: false };
    assert_eq!(connect(&paired, &device).await.unwrap(), methods);
    assert!(!file.exists());

    let store = Arc::new(Credentials::default());
    let key = device.clone().with_discovery_keys(store.clone());
    let check = async |enrolled| {
        let reply = connect(&paired, &key).await.unwrap();
        assert_eq!(reply, Nearby { enrolled, ..methods });
        let saved = store.read(&paired.hub_key).unwrap().unwrap();
        assert!(std::fs::read(&file).unwrap() == saved.as_bytes());
        saved
    };
    let initial = check(true).await;
    assert!(initial.as_bytes().eq(check(false).await.as_bytes()));
    std::fs::remove_file(&file).unwrap();
    let repaired = check(true).await;
    assert!(!repaired.as_bytes().eq(initial.as_bytes()));
    store.set(&paired.hub_key, None).unwrap();
    let current = check(true).await;
    assert!(!current.as_bytes().eq(repaired.as_bytes()));
    store.set(&paired.hub_key, Some(&initial)).unwrap();
    let matched = check(true).await;
    assert!(!matched.as_bytes().eq(current.as_bytes()));
    assert!(matched.as_bytes().eq(check(false).await.as_bytes()));
    std::fs::write(&file, b"partial").unwrap();
    assert!(!matched.as_bytes().eq(check(true).await.as_bytes()));
    hub.device_revoke(device.public().into()).await.unwrap();
    assert!(!file.exists());
    listener.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_write_reaches_the_caller_and_the_next_connection_repairs_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let device = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &device).await;
    let paired = listener.paired();
    let file = dir.path().join("discovery").join(device.public());
    let (release, wait) = std::sync::mpsc::channel();
    let locked = device
        .clone()
        .with_discovery_keys(Arc::new(Credentials { refuse_write: Some(Mutex::new(wait)), ..Credentials::default() }));
    let session = connect_v7(&paired, &locked, Route::Any).unwrap();
    // Discovery opened the first stream. Reading status needn't wait for the credential prompt.
    waiting::task::until(WITHIN, "the hub did not enroll the client", || file.exists()).await;
    let client = HubClient::new(session.rpc.client::<ClientToHub>().unwrap());
    client.status().snapshot().await.unwrap();
    assert!(!session.nearby.is_finished());
    release.send(()).unwrap();
    assert!(matches!(
        session.nearby.await.unwrap(),
        Err(ClientError::NoKey(why)) if why == "the store refused the write"
    ));
    drop(session.rpc);
    let previous = std::fs::read(&file).unwrap();
    let store = Arc::new(Credentials::default());
    let key = device.with_discovery_keys(store.clone());
    assert!(connect(&paired, &key).await.unwrap().enrolled);
    let saved = store.read(&paired.hub_key).unwrap().unwrap();
    assert!(previous != saved.as_bytes());
    assert!(std::fs::read(file).unwrap() == saved.as_bytes());
    listener.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_six_neither_enrolls_nor_repairs_a_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let secrets = Arc::new(Credentials::default());
    let client = ClientKey::make().with_discovery_keys(secrets.clone());
    let listener = Listener::offering(dir.path(), &hub, &client, &[ClientProtocol::V6]).await;
    let paired = listener.paired();
    let file = dir.path().join("discovery").join(client.public());
    let initial = DiscoveryKey::from_bytes([1; 32]);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, initial.as_bytes()).unwrap();
    tokio::task::spawn_blocking(move || {
        let connect = || {
            let connection = client_dial::connect(&paired, &client, Route::Any, "phone").unwrap();
            assert!(connection.hub_status().is_ok());
        };
        secrets.set(&paired.hub_key, None).unwrap();
        connect();
        assert!(secrets.read(&paired.hub_key).unwrap().is_none());
        assert!(std::fs::read(&file).unwrap() == initial.as_bytes());

        std::fs::remove_file(&file).unwrap();
        connect();
        assert!(secrets.read(&paired.hub_key).unwrap().is_none());
        assert!(!file.exists());
        secrets.set(&paired.hub_key, Some(&initial)).unwrap();
        connect();
        assert!(!file.exists());
        assert!(secrets.read(&paired.hub_key).unwrap().unwrap().as_bytes().eq(initial.as_bytes()));
    })
    .await
    .unwrap();
    listener.close().await;
}
