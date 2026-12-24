//! The pairing, application and recovery paths with a stand-in for the phone's Keychain.

use std::sync::Arc;

use client_endpoint::{ClientKey, DiscoveryKey, DiscoveryKeys, DiscoveryUnavailable, Pairings, Route};
use parking_lot::Mutex;
use protocol::client::hub::HubClient;
use protocol::model::HubKey;

use super::Running;

#[derive(Default)]
struct Secrets(Mutex<Option<(HubKey, DiscoveryKey)>>);

impl DiscoveryKeys for Secrets {
    fn read(&self, hub: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
        Ok(self.0.lock().as_ref().filter(|(id, _)| id == hub).map(|(_, key)| key.clone()))
    }

    fn set(&self, hub: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        *self.0.lock() = key.map(|key| (hub.clone(), key.clone()));
        Ok(())
    }
}

struct Locked;

impl DiscoveryKeys for Locked {
    fn read(&self, _: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
        Err(DiscoveryUnavailable("the store is locked".into()))
    }

    fn set(&self, _: &HubKey, _: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        panic!("a failed read must not cause a replacement")
    }
}

fn credentials() -> (ClientKey, Arc<Secrets>) {
    let secrets = Arc::new(Secrets::default());
    (ClientKey::make().with_discovery_keys(secrets.clone()), secrets)
}

#[tokio::test(flavor = "multi_thread")]
async fn revocation_follows_the_selected_key_across_pairing_again_and_a_change_of_name() {
    let running = Running::start().await;
    let (phone, _) = credentials();
    let file = running.paths.data_dir.join("discovery").join(phone.public());
    let manager = local_hub::connect_running(&running.runtime, &running.paths, "manager").unwrap();
    let pair = |key: &ClientKey, name| {
        let link = manager.pairing_start().unwrap().link;
        client_dial::pair(&running.runtime, &link, key, Route::RelaysOnly, name).unwrap()
    };
    pair(&phone, "Phone");
    let selected = manager.device_list().unwrap().pop().unwrap();
    assert_eq!(selected.id.as_str(), phone.public());

    running.local.device_revoke(&selected.id).unwrap();
    let replacement = pair(&phone, "Renamed");
    let other = ClientKey::make();
    pair(&other, "Phone");
    let connect = || client_dial::connect(&running.runtime, &replacement, &phone, Route::RelaysOnly, "phone");
    let live = connect().unwrap();
    assert!(live.hub_status().is_ok());
    assert!(file.exists());

    manager.device_revoke(&selected.id).unwrap();

    assert!(!file.exists());
    assert!(live.hub_status().is_err());
    assert!(connect().is_err_and(|error| error.is_unauthorized()));
    let current = manager.device_list().unwrap();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].id.as_str(), other.public());
    assert_eq!(current[0].name, "Phone");
    pair(&phone, "Renamed");
    assert!(connect().unwrap().hub_status().is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn forgetting_during_reconnect_then_pairing_again_keeps_only_the_new_discovery_key() {
    let running = Running::start().await;
    let first = running.local.pairing_start().unwrap().link;
    let again = running.local.pairing_start().unwrap().link;
    let (client, secrets) = credentials();
    let file = running.paths.data_dir.join("discovery").join(client.public());
    let runtime = running.runtime.clone();
    tokio::task::spawn_blocking(move || {
        let versions = Pairings::default();
        let id = HubKey::from(first.hub_key.clone());
        let for_hub = || client.clone().for_pairing(versions.current(&id));
        let old = client_dial::pair(&runtime, &first, &for_hub(), Route::RelaysOnly, "phone").unwrap();
        let reconnect = for_hub();
        let previous = secrets.read(&id).unwrap().unwrap();
        let late = versions.current(&id);
        let deletion = versions.forget(&id);
        assert!(matches!(
            client_dial::connect(&runtime, &old, &reconnect, Route::RelaysOnly, "phone"),
            Err(client_core::ClientError::Rpc(rrpc::Error::Disconnected))
        ));
        let new = client_dial::pair(&runtime, &again, &for_hub(), Route::RelaysOnly, "phone").unwrap();
        let replacement = secrets.read(&id).unwrap().unwrap();
        assert!(!replacement.as_bytes().eq(previous.as_bytes()));
        deletion.update(&*secrets, None).unwrap();
        late.update(&*secrets, Some(&previous)).unwrap();
        assert!(secrets.read(&id).unwrap().unwrap().as_bytes().eq(replacement.as_bytes()));
        let live = client_dial::connect(&runtime, &new, &for_hub(), Route::RelaysOnly, "phone").unwrap();
        assert!(live.hub_status().is_ok());
        assert!(std::fs::read(file).unwrap().eq(replacement.as_bytes()));
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_error_stops_the_dial_and_the_next_try_asks_the_store_again() {
    let running = Running::start().await;
    let link = running.local.pairing_start().unwrap().link;
    let (client, secrets) = credentials();
    let file = running.paths.data_dir.join("discovery").join(client.public());
    let runtime = running.runtime.clone();
    tokio::task::spawn_blocking(move || {
        let paired = client_dial::pair(&runtime, &link, &client, Route::RelaysOnly, "phone").unwrap();
        let initial = secrets.read(&paired.hub_key).unwrap().unwrap();
        let locked = client.clone().with_discovery_keys(Arc::new(Locked));
        let connect = |key| client_dial::connect(&runtime, &paired, key, Route::RelaysOnly, "phone");
        assert!(matches!(
            connect(&locked),
            Err(client_core::ClientError::NoKey(why)) if why == "the store is locked"
        ));
        assert!(std::fs::read(&file).unwrap() == initial.as_bytes());
        assert!(connect(&client).unwrap().hub_status().is_ok());
        let restored = secrets.read(&paired.hub_key).unwrap().unwrap();
        assert!(std::fs::read(&file).unwrap() == restored.as_bytes());
    })
    .await
    .unwrap();
}

struct RefuseOnce {
    writing: std::sync::mpsc::Sender<()>,
    release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    saved: Secrets,
}

impl DiscoveryKeys for RefuseOnce {
    fn read(&self, hub: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
        self.saved.read(hub)
    }

    fn set(&self, hub: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        if let Some(release) = self.release.lock().take() {
            self.writing.send(()).unwrap();
            release.recv_timeout(super::WITHIN).unwrap();
            return Err(DiscoveryUnavailable("the store refused the write".into()));
        }
        self.saved.set(hub, key)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_discovery_write_can_wait_past_readiness_and_a_refusal_stops_only_that_link_until_retry() {
    use client_core::link::{Link, LinkState};

    let running = Running::start().await;
    let link = running.local.pairing_start().unwrap().link;
    let device = ClientKey::make();
    let paired = client_dial::pair(&running.runtime, &link, &device, Route::RelaysOnly, "phone").unwrap();
    let file = running.paths.data_dir.join("discovery").join(device.public());
    let (writing, started) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let store = Arc::new(RefuseOnce { writing, release: Mutex::new(Some(held)), saved: Secrets::default() });
    let key = device.clone().with_discovery_keys(store.clone());
    let window = |key| Link::start(crate::Paired { runtime: running.runtime.clone(), hub: Some(paired.clone()), key });
    let other = window(device);
    let app = window(key);
    let hub = app.hub();
    waiting::task::until(super::WITHIN, "a save to start", || started.try_recv().is_ok()).await;
    waiting::task::until(super::WITHIN, "both windows to catch up", || hub.caught_up() && other.hub().caught_up())
        .await;
    let other_round = other.hub().round();
    assert!(hub.client::<HubClient>().status().snapshot().await.is_ok());
    let initial = std::fs::read(&file).unwrap();

    release.send(()).unwrap();
    waiting::task::until(
        super::WITHIN,
        "the error to reach the app",
        || matches!(app.state(), LinkState::Stopped(why) if why.contains("the store refused the write")),
    )
    .await;
    assert!(!hub.caught_up());
    assert!(store.read(&paired.hub_key).unwrap().is_none());

    app.connect_now();
    waiting::task::until(super::WITHIN, "the manual retry to repair discovery", || {
        hub.caught_up() && store.read(&paired.hub_key).unwrap().is_some()
    })
    .await;
    let saved = store.read(&paired.hub_key).unwrap().unwrap();
    assert!(initial != saved.as_bytes());
    assert!(std::fs::read(file).unwrap() == saved.as_bytes());
    assert!(other.hub().client::<HubClient>().status().snapshot().await.is_ok());
    assert_eq!(other.hub().round(), other_round);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires a LAN interface and permission to publish and browse multicast DNS"]
async fn a_cold_client_finds_the_restarted_hub_without_an_address_or_a_relay() {
    let mut running = Running::start().await;
    let (client, _) = credentials();
    let link = running.local.pairing_start().unwrap().link;
    let runtime = running.runtime.clone();
    let (mut saved, client) = tokio::task::spawn_blocking(move || {
        let paired = client_dial::pair(&runtime, &link, &client, Route::RelaysOnly, "phone").unwrap();
        assert!(paired.relay.is_some() && paired.direct.is_empty());
        (paired, client)
    })
    .await
    .unwrap();
    // Occupy the previous socket for the restart, as another process using the port would.
    let endpoint = running.paths.data_dir.join(protocol::paths::WORKER_ENDPOINT_FILE);
    let port = || {
        let record: serde_json::Value = serde_json::from_slice(&std::fs::read(&endpoint).unwrap()).unwrap();
        u16::try_from(record["port"].as_u64().unwrap()).unwrap()
    };
    let old = port();
    running.local.hub_shutdown().unwrap();
    running.stopped();
    let _busy = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, old)).unwrap();
    running.url = "http://127.0.0.1:9".to_string();
    running.start_again();
    assert_ne!(port(), old);
    // A new connection with no saved route must discover the hub independently.
    let mut recovery = saved.clone();
    recovery.relay = None;
    let phone = client.clone();
    let runtime = running.runtime.clone();
    let status = tokio::task::spawn_blocking(move || {
        client_dial::connect(&runtime, &recovery, &phone, Route::Any, "phone").unwrap().hub_status().unwrap()
    })
    .await
    .unwrap();
    assert_eq!(status.pid, running.local.hub_status().unwrap().pid);

    saved.relay = Some(running.url.clone());
    let id = client.public().into();
    let runtime = running.runtime.clone();
    let (peer, mut saved, client) = tokio::task::spawn_blocking(move || {
        let peer = client_dial::connect(&runtime, &saved, &client, Route::Any, "phone").unwrap();
        (peer, saved, client)
    })
    .await
    .unwrap();

    let reading = client_core::Hub::caught_up_on(&peer).network().network.unwrap();
    assert!(matches!(reading.path, Some(client_core::diagnostics::Path::Direct(_))));
    let path = running.dir.path().join("live");
    let project = running.seed_project(&path);
    assert!(peer.records().unwrap().projects.iter().any(|p| p.id == project.id));
    running.local.device_revoke(&id).unwrap();
    assert!(peer.hub_status().is_err());
    drop(peer);

    // A revoked client cannot use a remembered address to bypass the device list.
    saved.direct = vec![std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port()))];
    let runtime = running.runtime.clone();
    let refused =
        tokio::task::spawn_blocking(move || client_dial::connect(&runtime, &saved, &client, Route::Any, "phone"))
            .await
            .unwrap();
    assert!(refused.is_err_and(|error| error.is_unauthorized()));
}
