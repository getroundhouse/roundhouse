//! Feature fallbacks on an explicit JSON control connection.

use client_core::{Connection, OnHub};
use client_dial::Channel;
use client_endpoint::{ClientKey, Offer, PairedEndpoint, Route};
use protocol::client::hub::HubClient;
use protocol::client::mcp_oauth::McpOAuthClient;
use protocol::client::projects::ProjectsClient;
use protocol::client::providers::ProvidersClient;
use protocol::client::updates::HubUpdatesClient;
use protocol::dialing::{ClientProtocol, HubAddress};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::client_seven::{Listener, WITHIN};
use crate::hub::tests::hub_in;

fn connect(runtime: &tokio::runtime::Handle, address: &HubAddress, key: &ClientKey) -> client_core::Result<Connection> {
    let dialed = client_dial::block_on(runtime, async {
        let endpoint = PairedEndpoint::of(key, Route::Any, address).await?;
        endpoint.negotiate(address, Offer::Control).await
    })?
    .map_err(client_dial::refused_or_unreached)?;
    let client = Connection::over(Channel::new(dialed, runtime.clone(), None).control()?)?;
    client.hello(client_core::Introduction::on("desktop", "desktop"))?;
    Ok(client)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_control_serves_records_but_no_binary_projects() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::offering(dir.path(), &hub, &key, &[ClientProtocol::V6, ClientProtocol::Legacy]).await;
    let address = listener.address.clone();
    let runtime = tokio::runtime::Handle::current();
    let (opened, mut connections) = mpsc::unbounded_channel();
    let window = OnHub::connect(move || {
        let client = connect(&runtime, &address, &key)?;
        let _ = opened.send(client.clone());
        Ok(client)
    });
    let client = timeout(WITHIN, connections.recv()).await.unwrap().unwrap();
    waiting::task::until(WITHIN, "the records feed", || window.hub().caught_up()).await;
    let view = window.hub();
    assert_eq!(view.client::<HubClient>().status().snapshot().await.err(), Some(rrpc::Error::Unsupported));
    assert!(!view.has_mcp_oauth());
    assert!(client.start(Connection::update_status).recv().await.unwrap_err().is_unsupported());
    let card = client_core::ListWatch::new(view.client::<HubUpdatesClient>().current());
    waiting::task::until(WITHIN, "updates need Client 7", || card.current().err() == Some(rrpc::Error::Unsupported))
        .await;
    let providers = client_core::ListWatch::new(view.client::<ProvidersClient>().configurations());
    waiting::task::until(WITHIN, "providers need Client 7", || {
        providers.current().err() == Some(rrpc::Error::Unsupported)
    })
    .await;
    let tested = view.send(|api: ProvidersClient| api.test("local".into()));
    assert_eq!(tested.await.err(), Some(rrpc::Error::Unsupported));
    let clients = view.send(|api: McpOAuthClient| api.clients("r".into()));
    assert_eq!(clients.await.err(), Some(rrpc::Error::Unsupported));
    let projects = client_core::ListWatch::new(view.client::<ProjectsClient>().summaries());
    assert_eq!(projects.current(), Err(rrpc::Error::Unsupported));
    assert_eq!(hub.status().clients, 1);
    view.set_in_use(false);
    waiting::task::until(WITHIN, "the control client to report Idle", || hub.updates.clients.none()).await;
    drop((client, window));
    listener.close().await;
}
