//! Run the paired route over loopback. Only this listener may select Client 7.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use client_endpoint::{ClientKey, DialError, Offer, PairedEndpoint, Route};
use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays};
use protocol::client::hub::HubClient;
use protocol::client::projects::{Edit, ProjectsClient, Rename, RenameOutcome};
use protocol::client::v7::ClientToHub;
use protocol::dialing::{ClientProtocol, HubAddress};
use protocol::paths::AUTHORIZED_CLIENTS_FILE;
use rrpc::{Apply as _, Update};
use rrpc_runtime::Compression;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::{Endpoint, Incoming};
use crate::hub::tests::hub_in;
use crate::hub::{Counted, Hub};

const WITHIN: Duration = Duration::from_secs(10);

struct Listener {
    address: HubAddress,
    bound: Arc<HubEndpoint>,
    accepting: JoinHandle<()>,
    serving: JoinHandle<()>,
}

impl Listener {
    async fn start(dir: &Path, hub: &Arc<Hub>, key: &ClientKey) -> Self {
        let Incoming::Network(endpoints) = &hub.incoming else { panic!("expected network endpoints") };
        let clients = Clients {
            protocols: &[ClientProtocol::V7, ClientProtocol::V6],
            list: dir.join(AUTHORIZED_CLIENTS_FILE),
            pairing: false,
        };
        hub_endpoint::client_list::add(&clients.list, &key.public(), "phone").unwrap();
        let bound =
            HubEndpoint::bind(&dir.join("hub.key"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        let address = bound.address().await;
        let bound = Arc::new(bound);
        let accepting = tokio::spawn(endpoints.routes.clone().accept(bound.clone(), Endpoint::Relayed));
        let serving = endpoints.serve_clients(hub.clone()).unwrap();
        Self { address, bound, accepting, serving }
    }

    async fn close(self) {
        self.bound.close().await;
        self.accepting.await.unwrap();
        self.serving.abort();
    }
}

#[tokio::test]
async fn projects_can_open_on_stream_zero_and_revocation_ends_the_watch() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let address = &listener.address;
    let device = PairedEndpoint::of(&key, Route::Any, address).await.unwrap();
    let normal = device.negotiate(address, Offer::Application).await.unwrap();
    assert_eq!(normal.connection().alpn(), ClientProtocol::V6.alpn());
    normal.connection().close(0u32.into(), b"done");

    let wire = device.dial_protocol(address, ClientProtocol::V7).await.unwrap();
    let rpc = client_dial::start_v7(wire.clone(), device.closer(), Compression::Zstd).unwrap();
    let projects = ProjectsClient::new(rpc.client::<ClientToHub>().unwrap());
    let mut watch = projects.summaries().watch().await.unwrap();
    let project = watch.initial.projects.first().unwrap();
    assert_eq!(project.id.as_str(), "r");
    let (mut held, _reader) = wire.open_bi().await.unwrap();
    assert_eq!(held.id().index(), 1, "only the subscription opened a stream");
    held.write_all(b"r").await.unwrap();

    // A later call and the live update can both finish past an incomplete stream.
    let name = "Project-".repeat(12 * 1024);
    let size = u64::try_from(name.len()).unwrap();
    let before = wire.stats();
    let renamed = projects.rename(Rename { project: project.id.clone(), name: name.clone() }).await.unwrap();
    assert_eq!(renamed, RenameOutcome::Renamed { name: name.clone() });
    let Update::Value(change) = timeout(WITHIN, watch.next()).await.unwrap().unwrap() else { panic!() };
    assert!(matches!(change.first, Edit::Replace(row) if row.name == name));
    let after = wire.stats();
    assert!((1..size).contains(&(after.udp_tx.bytes - before.udp_tx.bytes)));
    assert!((1..size).contains(&(after.udp_rx.bytes - before.udp_rx.bytes)));

    let client = HubClient::new(rpc.client::<ClientToHub>().unwrap());
    assert_eq!(client.status().snapshot().await.unwrap().requests, 0);
    hub.device_revoke(key.public().as_str().into()).await.unwrap();
    let reason = timeout(WITHIN, wire.closed()).await.unwrap();
    assert!(client_endpoint::not_listed(&reason), "{reason}");
    assert_eq!(timeout(WITHIN, watch.next()).await.unwrap().err(), Some(rrpc::Error::Unauthorized));
    match device.dial_protocol(address, ClientProtocol::V7).await {
        Ok(peer) => assert!(client_endpoint::not_listed(&timeout(WITHIN, peer.closed()).await.unwrap())),
        Err(error) => assert!(matches!(error, DialError::NotListed)),
    }
    listener.close().await;
}

#[tokio::test]
async fn status_can_be_first_and_neither_reading_nor_watching_it_counts_as_work() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::start(dir.path(), &hub, &key).await;
    let device = PairedEndpoint::of(&key, Route::Any, &listener.address).await.unwrap();
    let wire = device.dial_protocol(&listener.address, ClientProtocol::V7).await.unwrap();
    let rpc = client_dial::start_v7(wire.clone(), device.closer(), Compression::Zstd).unwrap();
    let client = HubClient::new(rpc.client::<ClientToHub>().unwrap());
    let mut watch = client.status().watch().await.unwrap();
    assert_eq!(watch.initial.clients, 1);
    assert_eq!(watch.initial.requests, 0);
    assert_eq!(watch.initial.hub_version, hub.build().version());
    assert_eq!(watch.initial.build_number, hub.build().number());
    assert_eq!(watch.initial.through.get(), watch.through());
    assert_eq!(wire.open_bi().await.unwrap().0.id().index(), 1);
    assert_eq!(client.status().snapshot().await.unwrap(), watch.initial);

    let request = Counted::request(&hub);
    let busy = client.status().snapshot().await.unwrap();
    assert_eq!(busy.requests, 1);
    assert!(busy.through > watch.initial.through);
    let Update::Value(value) = timeout(WITHIN, watch.next()).await.unwrap().unwrap() else { panic!() };
    let mut shown = watch.initial.clone();
    assert_eq!(shown.apply(value.clone(), watch.initial.through.get()), Err(rrpc::Error::Malformed));
    assert_eq!(shown, watch.initial);
    shown.apply(value, watch.through()).unwrap();
    assert_eq!(shown, busy);
    wire.close(0u32.into(), b"done");
    assert_eq!(timeout(WITHIN, watch.next()).await.unwrap().err(), Some(rrpc::Error::Disconnected));
    waiting::task::until(WITHIN, "the hub still counted the first client", || hub.status().clients == 0).await;
    drop(request);

    // The work finished while the client was away. Its first read sees that without waiting for a tick.
    let wire = device.dial_protocol(&listener.address, ClientProtocol::V7).await.unwrap();
    let rpc = client_dial::start_v7(wire.clone(), device.closer(), Compression::Zstd).unwrap();
    let client = HubClient::new(rpc.client::<ClientToHub>().unwrap());
    let watch = client.status().watch().await.unwrap();
    let idle = &watch.initial;
    assert_eq!(idle.requests, 0);
    assert!(idle.through > busy.through);
    assert_eq!(idle.clients, 1);
    let projects = ProjectsClient::new(rpc.client::<ClientToHub>().unwrap());
    assert_eq!(projects.summaries().snapshot().await.unwrap().projects[0].id.as_str(), "r");
    wire.close(0u32.into(), b"done");
    listener.close().await;
}
