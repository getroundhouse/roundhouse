//! Hold the hub's ends of real client connections so tests can control when each is accepted, served or closed.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use client_core::{Connection, OnHub};
use client_dial::PairedHub;
use client_endpoint::{ClientKey, ConnectionError, PairedEndpoint, Route};
use connection_iroh::Connection as Wire;
use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays};
use protocol::client::admin::ClientInUse;
use protocol::client::projects::{Rename, RenameOutcome};
use protocol::dialing::ClientProtocol::{self, Legacy, V6, V7};
use protocol::dialing::NOT_LISTED;
use protocol::model::Rev;
use protocol::paths::AUTHORIZED_CLIENTS_FILE;
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::{Endpoint, clients};
use crate::hub::Hub;
use crate::hub::tests::hub_in;

pub(super) const WITHIN: Duration = Duration::from_secs(10);

pub(super) struct Listener {
    pub(super) hub: Arc<Hub>,
    endpoint: HubEndpoint,
    address: PairedHub,
    pub(super) key: ClientKey,
}

impl Listener {
    pub(super) async fn new(dir: &Path, protocols: &'static [ClientProtocol]) -> Self {
        Self::with_hub(dir, protocols, hub_in(dir)).await
    }

    pub(super) async fn with_hub(dir: &Path, protocols: &'static [ClientProtocol], hub: Arc<Hub>) -> Self {
        let key = ClientKey::make();
        let clients = Clients { protocols, list: dir.join(AUTHORIZED_CLIENTS_FILE), pairing: false };
        hub_endpoint::client_list::add(&clients.list, &key.public(), "phone").unwrap();
        let endpoint =
            HubEndpoint::bind(&dir.join("hub.key"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        let addr = endpoint.address().await;
        let address =
            PairedHub { hub_key: addr.key.into(), direct: addr.direct, relay: None, hub_name: "studio".into() };
        Self { hub, endpoint, address, key }
    }

    pub(super) fn window(&self) -> (OnHub, mpsc::UnboundedReceiver<Connection>) {
        let (address, key) = (self.address.clone(), self.key.clone());
        let (opened, connections) = mpsc::unbounded_channel();
        let link = OnHub::connect(move || {
            let connection = client_dial::connect(&address, &key, Route::Any, "desktop")?;
            let _ = opened.send(connection.clone());
            Ok(connection)
        });
        (link, connections)
    }

    pub(super) fn dial(&self) -> tokio::task::JoinHandle<client_core::Result<Connection>> {
        let (address, key) = (self.address.clone(), self.key.clone());
        tokio::task::spawn_blocking(move || client_dial::connect(&address, &key, Route::Any, "phone"))
    }

    async fn accept(&self, expected: ClientProtocol) -> Wire {
        let wire = timeout(WITHIN, async { self.endpoint.accept().await.unwrap().await.unwrap() }).await.unwrap();
        assert_eq!(wire.alpn(), expected.alpn());
        assert_eq!(connection_iroh::remote_key(&wire), self.key.public());
        wire
    }

    async fn serve(&self, protocol: ClientProtocol) -> Wire {
        let wire = self.accept(protocol).await;
        tokio::spawn(clients::serve(self.hub.clone(), wire.clone(), Endpoint::Relayed, protocol));
        wire
    }

    pub(super) async fn pair(&self) -> [Wire; 2] {
        [self.serve(V7).await, self.serve(V6).await]
    }

    pub(super) async fn empty(&self) {
        waiting::task::until(WITHIN, "a connection outlived the window", || {
            self.hub.status().clients == 0
                && self.hub.updates.clients.none()
                && self.hub.remote.connection_count(&self.key.public().into()) == 0
        })
        .await;
        self.endpoint.close().await;
    }
}

#[tokio::test]
async fn revocation_between_handshake_and_first_request_blocks_every_listed_protocol() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let address = listener.endpoint.address().await;
    let device = PairedEndpoint::of(&listener.key, Route::Any, &address).await.unwrap();
    let id = listener.key.public().into();
    let mut connections = Vec::new();
    for (protocol, first) in [(V7, b"\0"), (V6, b"{"), (Legacy, b"{")] {
        // The dial can finish while the hub is still checking the key. Wait for both ends of the handshake.
        let (dialed, _) = tokio::join!(device.dial_protocol(&address, protocol), listener.serve(protocol));
        let wire = dialed.unwrap();
        let stream = wire.open_bi().await.unwrap();
        connections.push((protocol, wire, stream, first));
    }

    // The hub cannot see a stream until its first byte, so none of these connections is registered for revocation.
    assert_eq!(listener.hub.remote.connection_count(&id), 0);
    listener.hub.device_revoke(id).await.unwrap();

    for (_, _, (send, _), first) in &mut connections {
        send.write_all(*first).await.unwrap();
    }
    for (protocol, wire, _stream, _) in connections {
        let reason = timeout(WITHIN, wire.closed()).await.unwrap_or_else(|_| panic!("{protocol:?} stayed open"));
        let ConnectionError::ApplicationClosed(close) = reason else { panic!("{protocol:?} closed with {reason}") };
        assert_eq!(close.error_code, NOT_LISTED.into(), "{protocol:?}");
    }
    listener.empty().await;
}

pub(super) async fn ready(window: &OnHub, connections: &mut mpsc::UnboundedReceiver<Connection>) -> Connection {
    let connection = timeout(WITHIN, connections.recv()).await.unwrap().unwrap();
    waiting::task::until(WITHIN, "never caught up", || window.hub().caught_up()).await;
    let snapshot = window.hub().records().unwrap().snapshot();
    assert!(snapshot.project(&"r".into()).is_some());
    assert_eq!(snapshot.agents().described().len(), 1);
    connection
}

#[tokio::test]
async fn slow_recovery_retries_the_opening_status_within_the_dial_budget() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let dialing = listener.dial();
    let wire = listener.accept(V7).await;
    let (send, _recv) = timeout(WITHIN, wire.accept_bi()).await.unwrap().unwrap();
    assert_eq!(send.id().index(), 0);
    // Hold serving until the first read has expired, as recovery can hold the application connection.
    assert!(timeout(WITHIN, send.stopped()).await.unwrap().unwrap().is_some());
    tokio::spawn(clients::serve(listener.hub.clone(), wire, Endpoint::Relayed, V7));
    listener.serve(V6).await;
    let connected = timeout(WITHIN, dialing).await.unwrap().unwrap().unwrap();
    assert_eq!(connected.hub_version(), listener.hub.build().version());
    drop(connected);
    listener.empty().await;
}

async fn activity(window: &OnHub, active: bool) {
    window.hub().set_in_use(active);
    timeout(WITHIN, window.hub().commands().finished().recv_async()).await.unwrap().unwrap();
}

#[tokio::test]
async fn two_windows_count_once_each_and_losing_either_wire_replaces_only_its_pair() {
    let dir = tempfile::tempdir().unwrap();
    let mut listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let (other, mut second) = listener.window();
    let _pair = listener.pair().await;
    let idle = ready(&other, &mut second).await;
    activity(&other, false).await;
    assert!(listener.hub.updates.clients.none());
    // A late control report cannot put the companion back in use.
    idle.start(|c| c.call(ClientInUse { in_use: true })).recv().await.unwrap();
    assert!(listener.hub.updates.clients.none());

    // As after discovery, the endpoint knows a live path even if the pairing names no address.
    listener.address.direct.clear();
    let (window, mut connections) = listener.window();
    let hub = window.hub();
    let mut pair = listener.pair().await;
    let mut client = ready(&window, &mut connections).await;
    assert_eq!(hub.device().unwrap().as_str(), listener.key.public());
    assert!(!listener.hub.updates.clients.none());
    assert_eq!(hub.status().unwrap().snapshot().await.unwrap().reading.clients, 2);
    assert_eq!(listener.hub.remote.connection_count(&listener.key.public().into()), 4);
    activity(&window, false).await;
    assert!(listener.hub.updates.clients.none());

    hub.rename_project("r".into(), "Beta".into()).recv().await.unwrap();
    let names = hub.watch_projects();
    for lost in [0, 1] {
        let round = hub.round();
        let mut status = hub.status().unwrap().watch().await.unwrap();
        pair[lost].close(0u32.into(), b"lost");
        timeout(WITHIN, pair[1 - lost].closed()).await.unwrap();
        assert!(timeout(WITHIN, status.next()).await.unwrap().is_err());
        assert!(client.is_disconnected());
        assert!(client.start(Connection::agent_list).recv().await.is_err());
        let late_failure = client.application_failed();
        pair = listener.pair().await;
        client = ready(&window, &mut connections).await;
        late_failure(client_core::ClientError::NoKey("old credential prompt".into()));
        assert_ne!(hub.round(), round);
        waiting::task::until(WITHIN, "lost rename or stale watch", || {
            names.current().unwrap().is_some_and(|list| list.fresh && list.value.projects[0].name == "Beta")
                && listener.hub.updates.clients.none()
        })
        .await;
        assert_eq!(idle.status().unwrap().snapshot().await.unwrap().reading.clients, 2);
    }
    drop((client, window, idle, other));
    listener.empty().await;
}

#[tokio::test]
async fn explicit_control_serves_records_but_no_binary_projects() {
    use client_dial::Channel;
    use client_endpoint::Offer;
    use protocol::client::updates::{Check, Reading};
    use protocol::model::{HubUpdate, Observation, Observed, ReleaseOffer};

    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), &[V6, ClientProtocol::Legacy]).await;
    let offered = Observed::AsOf { value: ReleaseOffer { version: Some("0.1.9".into()) }, as_of_ms: 11 };
    listener.hub.seed_observation(Observation::ReleaseOffered { offered, rev: Rev::default() }).await.unwrap();
    listener
        .hub
        .seed_hub_update(HubUpdate {
            looked_at_ms: 22,
            problem: Some("offline".into()),
            attempt: None,
            rev: Rev::default(),
        })
        .await
        .unwrap();
    let address = listener.endpoint.address().await;
    let device = PairedEndpoint::of(&listener.key, Route::Any, &address).await.unwrap();
    let (opened, mut connections) = mpsc::unbounded_channel();
    let window = OnHub::connect(move || {
        let dialed = client_dial::block_on(device.negotiate(&address, Offer::Control))?
            .map_err(client_dial::refused_or_unreached)?;
        let client = Connection::over(Channel::new(dialed, None).control()?)?;
        client.hello(client_core::Introduction::on("desktop", "desktop"))?;
        let _ = opened.send(client.clone());
        Ok(client)
    });
    let _control = listener.serve(V6).await;
    let client = ready(&window, &mut connections).await;
    assert_eq!(window.hub().status().err(), Some(rrpc::Error::Unsupported));
    assert!(!window.hub().has_mcp_oauth());
    let update = client.start(Connection::update_status).recv().await.unwrap();
    assert_eq!(
        update.check,
        Check::Failed {
            at_ms: 22,
            reason: "offline".into(),
            previous: Some(Reading { at_ms: 11, version: Some("0.1.9".into()) })
        }
    );
    let card = window.hub().watch_updates();
    let records = window.hub().records().unwrap().snapshot();
    waiting::task::until(WITHIN, "the offer from the records", || card.updates(&records).as_deref() == Some(&update))
        .await;
    let providers = window.hub().watch_providers();
    waiting::task::until(WITHIN, "providers need Client 7", || {
        providers.current().err() == Some(rrpc::Error::Unsupported)
    })
    .await;
    assert!(window.hub().test_provider("local".into()).recv().await.unwrap_err().is_unsupported());
    assert!(window.hub().oauth_clients("r".into()).recv().await.unwrap_err().is_unsupported());
    let projects = window.hub().watch_projects();
    assert_eq!(projects.current(), Err(rrpc::Error::Unsupported));
    assert_eq!(listener.hub.status().clients, 1);
    activity(&window, false).await;
    assert!(listener.hub.updates.clients.none());
    drop((window, client));
    listener.empty().await;
}

#[tokio::test]
async fn dropping_either_wire_during_hello_fails_the_dial_and_leaves_another_window_alone() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let (window, mut connections) = listener.window();
    let _pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    for lost in [0, 1] {
        let connecting = listener.dial();
        let pair = [listener.serve(V7).await, listener.accept(V6).await];
        let (_send, mut recv) = timeout(WITHIN, pair[1].accept_bi()).await.unwrap().unwrap();
        let first: protocol::client::ClientFrame = connection_iroh::read_frame(&mut recv).await.unwrap();
        let protocol::client::ClientRequest::Hello(hello) = first.request else { panic!() };
        assert!(hello.client_7_companion);
        pair[lost].close(0u32.into(), b"gone during hello");
        timeout(WITHIN, pair[1 - lost].closed()).await.unwrap();
        assert!(timeout(WITHIN, connecting).await.unwrap().unwrap().is_err());
        assert!(client.status().unwrap().snapshot().await.is_ok());
    }
    drop((client, window));
    listener.empty().await;
}

#[tokio::test]
async fn refusing_the_opening_read_ends_only_that_dial_without_trying_six() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let (window, mut connections) = listener.window();
    let _pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    // An immediate Timeout or Unsupported reply, or revocation before a reply.
    for reply in [Some(1), Some(3), None] {
        let connecting = listener.dial();
        let wire = listener.accept(V7).await;
        let (mut send, _recv) = timeout(WITHIN, wire.accept_bi()).await.unwrap().unwrap();
        if let Some(code) = reply {
            send.write_all(&[0, 0, 0, 5, 0x82, 1, 0xa1, 1, code]).await.unwrap();
            send.finish().unwrap();
        } else {
            wire.close(protocol::dialing::REVOKED.into(), b"revoked");
        }
        assert!(timeout(WITHIN, wire.accept_bi()).await.unwrap().is_err(), "retried the opening read");
        let error = timeout(WITHIN, connecting).await.unwrap().unwrap().err().unwrap();
        match reply {
            None => assert!(error.is_unauthorized(), "{error}"),
            Some(1) => {
                assert!(matches!(error, client_core::ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut));
            }
            Some(_) => assert!(error.is_unsupported(), "{error}"),
        }
        assert_eq!(client.status().unwrap().snapshot().await.unwrap().reading.clients, 1);
    }
    drop((client, window));
    listener.empty().await;
}

#[tokio::test]
async fn quitting_after_a_save_starts_keeps_both_wires_until_the_write_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    let (window, mut connections) = listener.window();
    let pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    let (release, held) = std::sync::mpsc::channel();
    let save = client.start(move |connection| {
        held.recv_timeout(WITHIN).unwrap();
        Ok(connection.send_project_rename(Rename { project: "r".into(), name: "Saved".into() })?)
    });
    let finished = window.hub().commands().finished();
    drop((client, window));
    // The connector is gone. Nothing can reconnect or finish the save on a different pair.
    assert!(timeout(WITHIN, connections.recv()).await.unwrap().is_none());
    assert!(finished.is_empty());
    release.send(()).unwrap();
    assert_eq!(timeout(WITHIN, save.recv()).await.unwrap().unwrap(), RenameOutcome::Renamed);
    timeout(WITHIN, finished.recv_async()).await.unwrap().unwrap();
    assert_eq!(listener.hub.project_list().await.unwrap().projects[0].name, "Saved");
    for wire in pair {
        timeout(WITHIN, wire.closed()).await.unwrap();
    }
    listener.empty().await;
}

#[tokio::test]
async fn a_window_tests_the_provider_from_its_records_on_one_binding() {
    use std::fs;

    use protocol::client::providers::TestOutcome;

    use crate::provider_set::tests::{assert_one_launch, recording, recording_args};

    let dir = tempfile::tempdir().unwrap();
    let providers = recording(dir.path());
    let program = providers.program(&"elsewhere".into()).unwrap().clone();
    let hub = Arc::new(crate::hub::tests::hub_with_provider(dir.path(), program));
    hub.publish_providers().await;
    let listener = Listener::with_hub(dir.path(), ClientProtocol::SUPPORTED, hub).await;
    let (window, mut connections) = listener.window();
    let _pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    let view = window.hub();
    let round = view.round();
    let records = view.records().unwrap().snapshot();
    let saved = records.providers().iter().find(|p| p.name.as_str() == "elsewhere").unwrap();
    let test = || view.test_provider(saved.name.clone());

    // Listing local instances would fail. Only the remote connection requires a scan.
    fs::write(dir.path().join("instances"), []).unwrap();
    assert_eq!(view.test_provider("local".into()).recv().await.unwrap(), TestOutcome::Reachable);
    assert_eq!(view.test_provider("missing".into()).recv().await.unwrap(), TestOutcome::Missing);
    let root = dir.path().join("recording-provider");
    let instances = root.join("instances");
    fs::create_dir(&instances).unwrap();
    assert_eq!(test().recv().await.unwrap(), TestOutcome::Reachable);

    // Each child writes this at binding, even if the system reuses a PID.
    fs::remove_file(root.join("made.binding")).unwrap();
    fs::remove_dir(&instances).unwrap();
    fs::write(&instances, []).unwrap();
    assert_eq!(test().recv().await.unwrap(), TestOutcome::InventoryUnavailable);
    fs::remove_file(&instances).unwrap();
    let machine = instances.join("machine");
    fs::create_dir_all(&machine).unwrap();
    fs::write(machine.join("epoch"), "local:42").unwrap();
    assert_eq!(test().recv().await.unwrap(), TestOutcome::Reachable);
    assert_eq!(view.round(), round);
    for file in ["made.binding", "made", "made.started", "tickets"] {
        assert!(!root.join(file).try_exists().unwrap(), "the provider wrote {file}");
    }

    drop((window, client));
    listener.empty().await;
    listener.hub.shut_down_providers().await;
    assert_one_launch(&root, &recording_args(&root));
}
