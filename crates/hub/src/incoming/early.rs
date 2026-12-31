//! What a client hears from a hub that's listening before it can serve anyone.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use client_core::{ClientError, Connection, ControlConnection, Introduction};
use client_endpoint::{ClientEndpoint, ClientKey, Offer};
use hub_endpoint::Relays;
use protocol::client::startup::{HubStartupClient, Startup, StartupFailure};
use protocol::client::updates::HubUpdatesClient;
use protocol::paths::{AUTHORIZED_CLIENTS_FILE, LOOPBACK_WORKER_ADDRESS_FILE};
use rrpc::Error;
use rrpc_runtime::Compression;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use waiting::task::for_signal;

use super::{Endpoint, EndpointPorts, Endpoints, Incoming};
use crate::hub::tests::hub_in;

async fn listed(dir: &Path) -> ClientEndpoint {
    let client = ClientEndpoint::bind(&ClientKey::make()).await.unwrap();
    hub_endpoint::client_list::add(&dir.join(AUTHORIZED_CLIENTS_FILE), &client.key(), "desktop").unwrap();
    client
}

/// The connection goes on as the app's or the CLI's does. Each step it hears comes on the channel.
async fn connecting(dir: &Path) -> (JoinHandle<client_core::Result<Connection>>, mpsc::UnboundedReceiver<Startup>) {
    let wire = listed(dir).await.negotiate(&dir.join(LOOPBACK_WORKER_ADDRESS_FILE), Offer::Application).await.unwrap();
    let (steps, heard) = mpsc::unbounded_channel();
    let introduction = Introduction { control: ControlConnection::Omit, .."cli".into() };
    let introduction = introduction.hearing_start(move |step| drop(steps.send(step.clone())));
    let runtime = Handle::current();
    let connecting = tokio::task::spawn_blocking(move || {
        let local = client_dial::Channel::new(wire, runtime, Some(Box::new(|| true)));
        // Waiting for the hub to start takes none of the dial's time.
        local.connect(introduction, Instant::now() + waiting::LIMIT)
    });
    (connecting, heard)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_how_the_start_goes_and_is_then_served_on_the_same_connection() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let Incoming::Network { endpoints, .. } = &hub.incoming else { panic!("expected network endpoints") };
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    let (connecting, mut heard) = connecting(dir.path()).await;
    let mut next = async || for_signal("the next step", heard.recv()).await;
    assert_eq!(next().await, Some(Startup::Starting));
    assert!(hub.updates.clients.none(), "it isn't admitted yet");

    endpoints.say(Startup::UpdatingDatabase { percent: 43 });
    assert_eq!(next().await, Some(Startup::UpdatingDatabase { percent: 43 }));
    let serving = endpoints.serve_clients(hub.clone()).unwrap();

    assert_eq!(next().await, Some(Startup::Ready));
    let connection = for_signal("the hub to serve it", connecting).await.unwrap().unwrap();
    assert_eq!(connection.hub_version(), hub.build().version());
    assert_eq!(connection.status().unwrap().snapshot().await.unwrap().reading.clients, 1);
    // One that connects now is served at once, as if it had never been starting.
    let (connecting, mut heard) = super::early::connecting(dir.path()).await;
    let _second = for_signal("the hub to serve another", connecting).await.unwrap().unwrap();
    assert_eq!(heard.recv().await, None);
    serving.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_starting_hub_refuses_every_other_call_and_a_client_revoked_meanwhile_is_never_served() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let Incoming::Network { endpoints, .. } = &hub.incoming else { panic!("expected network endpoints") };
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    let device = listed(dir.path()).await;
    let dialed = device.negotiate(&dir.path().join(LOOPBACK_WORKER_ADDRESS_FILE), Offer::Application).await.unwrap();
    let wire = dialed.connection().clone();
    let client =
        client_dial::start_v7(&Handle::current(), wire.clone(), dialed.into_parts().1, Compression::Plain).unwrap();
    let mut startup = client.application_client::<HubStartupClient>().unwrap().current().watch().await.unwrap();
    assert_eq!(startup.initial, Startup::Starting);
    let updates = client.application_client::<HubUpdatesClient>().unwrap();
    assert_eq!(updates.current().snapshot().await.err(), Some(Error::Unavailable));
    assert_eq!(updates.check().await.err(), Some(Error::Unavailable));

    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    hub.revoke_device(&manager, device.key().as_str().into()).await.unwrap();
    let serving = endpoints.serve_clients(hub.clone()).unwrap();

    let reason = for_signal("the hub to close it", wire.closed()).await;
    assert!(client_endpoint::not_listed(&reason), "{reason}");
    assert!(startup.next().await.is_err(), "it was never ready");
    serving.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_why_a_hub_couldnt_start_even_if_it_connects_after() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join(AUTHORIZED_CLIENTS_FILE);
    let endpoints = Arc::new(Endpoints::new(dir.path(), &list, Relays::None, EndpointPorts::PRODUCT));
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    let saying = tokio::spawn({
        let endpoints = endpoints.clone();
        async move { endpoints.say_failed(StartupFailure::DiskFull).await }
    });

    let (connecting, mut heard) = connecting(dir.path()).await;

    let refused = for_signal("the client to be told", connecting).await.unwrap().err().unwrap();
    assert!(matches!(&refused, ClientError::DidntStart(StartupFailure::DiskFull)), "{refused:?}");
    assert!(refused.needs_a_person());
    assert_eq!(heard.recv().await, Some(Startup::Failed(StartupFailure::DiskFull)));
    for_signal("the hub to stop listening", saying).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_whose_hub_goes_while_it_starts_finds_out_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let list = dir.path().join(AUTHORIZED_CLIENTS_FILE);
    let endpoints = Arc::new(Endpoints::new(dir.path(), &list, Relays::None, EndpointPorts::PRODUCT));
    endpoints.listen(Endpoint::Loopback).await.unwrap();
    let (connecting, mut heard) = connecting(dir.path()).await;
    assert_eq!(for_signal("the first step", heard.recv()).await, Some(Startup::Starting));

    endpoints.close().await;

    let error = for_signal("the client to find out", connecting).await.unwrap().err().unwrap();
    assert!(error.is_disconnected(), "{error:?}");
}
