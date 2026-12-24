use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::{AgentCatalogClient, Choices, RefreshOutcome};
use protocol::dialing::ClientProtocol;
use protocol::model::ModelListKey;
use tokio::time::timeout;

use super::dual_client::{Listener, WITHIN, ready};
use crate::hub::AgentOffer;

fn synthetic(dir: &std::path::Path) -> (Arc<crate::hub::Hub>, ModelListKey, ModelCatalog) {
    let description = crate::hub::tests::described();
    let agent = description.kind;
    let hub = crate::hub::tests::hub_offering(dir, vec![AgentOffer::discoverable(description, None)]);
    let key = ModelListKey::Preflight { agent, provider: "local".into(), account: None, cli_version: None };
    let offer = protocol::fixtures::offer("pear", "Pear", &[Effort::Low, Effort::High], Effort::High);
    let catalog = ModelCatalog { offered: vec![offer], default_model: None };
    (hub, key, catalog)
}

#[tokio::test]
async fn model_choices_come_only_from_the_hub_wide_catalog_watch_and_reconnect_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, key, mut catalog) = synthetic(dir.path());
    hub.model_list_answered(&key, catalog.clone()).await;
    let listener = Listener::with_hub(dir.path(), ClientProtocol::SUPPORTED, hub.clone()).await;
    let (window, mut connections) = listener.window();
    let pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    let app = window.hub();
    let before = app.records().unwrap().snapshot();
    assert!(before.list_of_models(&key).is_none());
    let watch = client_core::ListWatch::new(app.client::<AgentCatalogClient>().current());
    let other = client_core::ListWatch::new(app.client::<AgentCatalogClient>().current());
    waiting::task::until(WITHIN, "initial catalog", || watch.current().ok().flatten().is_some_and(|l| l.fresh)).await;
    let initial = watch.current().unwrap().unwrap();
    assert!(initial.fresh);
    assert_eq!(initial.value.entry(&key).unwrap().choices.catalog(), Some(&catalog));
    assert!(Arc::ptr_eq(&initial.value, &other.current().unwrap().unwrap().value));

    let lookup = hub.model_list_asking(&key).await;
    hub.model_list_settled(&key, lookup, Err("busy")).await;
    waiting::task::until(WITHIN, "failed refresh", || {
        let state = watch.current().unwrap().unwrap();
        let entry = state.value.entry(&key).unwrap();
        entry.choices.catalog() == Some(&catalog) && matches!(entry.choices, Choices::Failed { .. })
    })
    .await;
    catalog.offered[0].label = "Peach".into();
    hub.model_list_answered(&key, catalog.clone()).await;
    waiting::task::until(WITHIN, "replacement", || {
        other.current().unwrap().unwrap().value.entry(&key).unwrap().choices.catalog() == Some(&catalog)
    })
    .await;
    assert!(!app.records().unwrap().snapshot().changes_since(&before).model_lists());

    // Disconnect and reconnect: the hub-wide catalog watch automatically reconnects on the replacement link.
    let _ = other.changed().try_recv();
    pair[0].close(0u32.into(), b"lost");
    timeout(WITHIN, other.changed().recv_async()).await.unwrap().unwrap();
    assert!(!other.current().unwrap().unwrap().fresh);
    let _replacement = listener.pair().await;
    let next = ready(&window, &mut connections).await;
    waiting::task::until(WITHIN, "reconnected catalog", || other.current().ok().flatten().is_some_and(|l| l.fresh))
        .await;
    let key = ModelListKey::Static { agent: key.agent() };
    let outcome = app.send(|api: AgentCatalogClient| api.refresh(key)).await.unwrap();
    assert!(matches!(outcome, RefreshOutcome::Unavailable { .. }));
    drop((watch, other, next, client, window));
    listener.empty().await;
}
