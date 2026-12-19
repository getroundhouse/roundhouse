//! Feature fallbacks on an explicit JSON control connection.

use client_core::{Connection, OnHub};
use client_dial::Channel;
use client_endpoint::{ClientKey, Offer, PairedEndpoint, Route};
use protocol::dialing::{ClientProtocol, HubAddress};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::client_seven::{Listener, WITHIN};
use crate::hub::tests::hub_in;

pub(super) fn connect(address: &HubAddress, key: &ClientKey) -> client_core::Result<Connection> {
    let dialed = client_dial::block_on(async {
        let endpoint = PairedEndpoint::of(key, Route::Any, address).await?;
        endpoint.negotiate(address, Offer::Control).await
    })?
    .map_err(client_dial::refused_or_unreached)?;
    let client = Connection::over(Channel::new(dialed, None).control()?)?;
    client.hello(client_core::Introduction::on("desktop", "desktop"))?;
    Ok(client)
}

#[tokio::test]
async fn explicit_control_serves_records_but_no_binary_projects() {
    use protocol::client::updates::{Check, Reading};
    use protocol::model::{HubUpdate, Observation, Observed, ReleaseOffer, Rev};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let key = ClientKey::make();
    let listener = Listener::offering(dir.path(), &hub, &key, &[ClientProtocol::V6, ClientProtocol::Legacy]).await;
    let offered = Observed::AsOf { value: ReleaseOffer { version: Some("0.1.9".into()) }, as_of_ms: 11 };
    hub.seed_observation(Observation::ReleaseOffered { offered, rev: Rev::default() }).await.unwrap();
    hub.seed_hub_update(HubUpdate {
        looked_at_ms: 22,
        problem: Some("offline".into()),
        attempt: None,
        rev: Rev::default(),
    })
    .await
    .unwrap();
    let address = listener.address.clone();
    let (opened, mut connections) = mpsc::unbounded_channel();
    let window = OnHub::connect(move || {
        let client = connect(&address, &key)?;
        let _ = opened.send(client.clone());
        Ok(client)
    });
    let client = timeout(WITHIN, connections.recv()).await.unwrap().unwrap();
    waiting::task::until(WITHIN, "the records feed", || window.hub().caught_up()).await;
    let view = window.hub();
    assert_eq!(view.status().err(), Some(rrpc::Error::Unsupported));
    assert!(!view.has_mcp_oauth());
    let update = client.start(Connection::update_status).recv().await.unwrap();
    assert_eq!(
        update.check,
        Check::Failed {
            at_ms: 22,
            reason: "offline".into(),
            previous: Some(Reading { at_ms: 11, version: Some("0.1.9".into()) })
        }
    );
    let card = view.watch_updates();
    let records = view.records().unwrap().snapshot();
    waiting::task::until(WITHIN, "the offer from the records", || card.updates(&records).as_deref() == Some(&update))
        .await;
    let providers = view.watch_providers();
    waiting::task::until(WITHIN, "providers need Client 7", || {
        providers.current().err() == Some(rrpc::Error::Unsupported)
    })
    .await;
    assert!(view.test_provider("local".into()).recv().await.unwrap_err().is_unsupported());
    assert!(view.oauth_clients("r".into()).recv().await.unwrap_err().is_unsupported());
    let projects = view.watch_projects();
    assert_eq!(projects.current(), Err(rrpc::Error::Unsupported));
    assert_eq!(hub.status().clients, 1);
    view.set_in_use(false);
    waiting::task::until(WITHIN, "the control client to report Idle", || hub.updates.clients.none()).await;
    drop((client, window));
    listener.close().await;
}
