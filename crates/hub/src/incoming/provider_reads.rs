use std::sync::Arc;

use client_core::OnHub;
use protocol::client::providers::ProvidersClient;
use protocol::dialing::ClientProtocol;
use tokio::time::timeout;

use super::dual_client::{Listener, WITHIN};
use crate::hub::Hub;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_offline_save_reaches_both_readers_and_revocation_forgets_both() {
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::model::{ProviderName, ProviderStatus};

    let dir = tempfile::tempdir().unwrap();
    let file = serde_json::json!({
        "providers":[{"name":"farm","program":dir.path().join("roundhouse-provider-studio"),"args":["private-argument"]}],
        "settings":{"farm":{"label":"Build lab","project":"r","default_size":"Large",
            "sizes":{"Large":{"cpus":8,"memory_mib":16384}}}}
    });
    let hub = Hub::with_saved_providers(dir.path(), file).await;
    let listener = Listener::with_hub(dir.path(), ClientProtocol::SUPPORTED, hub).await;
    let dial = listener.dial();
    let _pair = listener.pair().await;
    let client = timeout(WITHIN, dial).await.unwrap().unwrap().unwrap();
    let view = client_core::Hub::caught_up_on(&client);
    let picker = client_core::ListWatch::new(view.client::<ProvidersClient>().configurations());
    let editor = client_core::ListWatch::new(view.client::<ProvidersClient>().configurations());
    let name = ProviderName::from("farm");
    let edit = |expected, change| view.ask(ChangeProvider { name: name.clone(), expected, change });
    let row = || editor.current().unwrap()?.value.items.iter().find(|p| p.name == name).cloned();
    assert!(edit(None, ProviderChange::Test).recv().await.is_err());
    waiting::task::until(WITHIN, "the offline provider", || row().is_some_and(|p| p.status == ProviderStatus::Failed))
        .await;
    let failed = row().unwrap();
    let mut settings = failed.settings.unwrap();
    assert_eq!(settings.size(None).unwrap().cpus, 8);
    assert_eq!(settings.project, Some("r".into()));
    assert_eq!(failed.kind.as_deref(), Some("studio"));
    settings.label = Some("Nightly".into());
    let change = || ProviderChange::Save { settings: settings.clone() };
    edit(Some(failed.rev), change()).recv().await.unwrap();
    assert!(edit(Some(failed.rev), change()).recv().await.unwrap_err().is_conflict());
    waiting::task::until(WITHIN, "the saved configuration and picker label", || {
        picker.current().unwrap().is_some_and(|list| {
            list.fresh
                && list.value.items.iter().any(|p| {
                    p.name == name
                        && p.rev > failed.rev
                        && p.label() == "Nightly"
                        && p.status == ProviderStatus::Failed
                        && p.settings.as_ref() == Some(&settings)
                })
        })
    })
    .await;
    assert!(Arc::ptr_eq(&editor.current().unwrap().unwrap().value, &picker.current().unwrap().unwrap().value));
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    listener.hub.revoke_device(&manager, listener.key.public().as_str().into()).await.unwrap();
    waiting::task::until(WITHIN, "provider data survived revocation", || {
        picker.current().err() == Some(rrpc::Error::Unauthorized)
            && editor.current().err() == Some(rrpc::Error::Unauthorized)
    })
    .await;
    drop((client, view));
    listener.empty().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_reconnect_forgets_the_offline_list_before_another_watch_can_open() {
    use protocol::client::{ApiError, ErrorCode};

    let dir = tempfile::tempdir().unwrap();
    let listener = Listener::new(dir.path(), ClientProtocol::SUPPORTED).await;
    listener.hub.publish_providers().await;
    let dial = listener.dial();
    let pair = listener.pair().await;
    let mut first = Some(timeout(WITHIN, dial).await.unwrap().unwrap().unwrap());
    let window =
        OnHub::connect(move || first.take().ok_or_else(|| ApiError::new(ErrorCode::Unauthorized, "revoked").into()));
    let picker = client_core::ListWatch::new(window.hub().client::<ProvidersClient>().configurations());
    waiting::task::until(WITHIN, "the initial provider list", || {
        window.hub().caught_up()
            && picker.current().unwrap().is_some_and(|list| list.fresh && !list.value.items.is_empty())
    })
    .await;
    pair[0].close(0u32.into(), b"lost");
    waiting::task::until(WITHIN, "a refused dial left the provider list visible", || {
        picker.current().err() == Some(rrpc::Error::Unauthorized)
    })
    .await;
    drop(window);
    listener.empty().await;
}
