use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog, Models};
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::client::agent_catalog::Choices;
use protocol::dialing::ClientProtocol;
use protocol::model::ModelListKey;
use tokio::time::timeout;

use super::dual_client::{Listener, WITHIN, ready};

fn synthetic(dir: &std::path::Path) -> (Arc<crate::hub::Hub>, ModelListKey, ModelCatalog) {
    let mut description = crate::hub::tests::described();
    description.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    let agent = description.kind;
    let hub = crate::hub::tests::hub_describing(dir, vec![description]);
    let key = ModelListKey::Preflight {
        agent,
        project: "r".into(),
        repository: Some("repo-r".into()),
        provider: "local".into(),
        account: None,
        cli_version: None,
    };
    let offer = protocol::fixtures::offer("pear", "Pear", &[Effort::Low, Effort::High], Effort::High);
    let catalog = ModelCatalog { offered: vec![offer], default_model: None };
    (hub, key, catalog)
}

#[tokio::test]
async fn model_choices_come_only_from_the_current_connections_shared_watch() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, key, mut catalog) = synthetic(dir.path());
    hub.model_list_answered(&key, catalog.clone()).await;
    let agent = key.agent();
    let listener = Listener::with_hub(dir.path(), ClientProtocol::SUPPORTED, hub.clone()).await;
    let (window, mut connections) = listener.window();
    let pair = listener.pair().await;
    let client = ready(&window, &mut connections).await;
    let app = window.hub();
    let round = app.round();
    let before = app.records().unwrap().snapshot();
    assert!(before.list_of_models(&key).is_none());
    let watch = app.watch_models(false).unwrap().unwrap();
    let other = client.watch_models().unwrap();
    let request = ModelsFor { agent, target: ModelTarget::Project("r".into()), again: false };
    let (selected, rev) = app.request_models(round, request.clone()).recv().await.unwrap();
    assert_eq!(selected, key);
    let initial = watch.current().unwrap().unwrap();
    assert!(initial.fresh && initial.value.through >= rev);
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
    let _ = other.changed().try_recv();
    pair[0].close(0u32.into(), b"lost");
    timeout(WITHIN, other.changed().recv_async()).await.unwrap().unwrap();
    let _replacement = listener.pair().await;
    let next = ready(&window, &mut connections).await;
    assert!(!other.current().unwrap().unwrap().fresh);
    assert!(app.request_models(round, ModelsFor { again: true, ..request }).recv().await.is_err());
    let new = next.watch_models().unwrap();
    waiting::task::until(WITHIN, "new watch", || new.current().unwrap().is_some()).await;
    assert!(!Arc::ptr_eq(&new.current().unwrap().unwrap().value, &other.current().unwrap().unwrap().value));
    drop((new, watch, other, next, client, window));
    listener.empty().await;
}
