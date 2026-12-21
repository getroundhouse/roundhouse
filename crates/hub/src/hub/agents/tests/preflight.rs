use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use protocol::client::accounts::AccountConnect;
use protocol::client::agent_catalog::{AgentCatalogClient, Choices, RefreshOutcome, Resolved};
use protocol::model::{AgentAccount, AgentKind, LoginToken, Observation, ProviderName};

use super::super::discovery::PreflightAnswer;
use super::super::model_lists::LookupState;
use super::pinning::{catalog, hub_with_providers, memory_provider, per_workspace_env, preflight, wait_answered};
use crate::hub::tests::store_of;

fn ambient_account(email: &str) -> AgentAccount {
    AgentAccount {
        id: Some(format!("codex:{email}").into()),
        logged_in: true,
        model_provider: Some("OpenAI".into()),
        plan: Some("pro".into()),
        login: Some("chatgpt".into()),
        email: Some(email.into()),
    }
}

#[tokio::test]
async fn ambient_preflight_records_machine_login_and_not_logged_in_clears_it_and_cached_models() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    let signed_in = Arc::new(AtomicBool::new(true));
    let is_signed_in = Arc::clone(&signed_in);
    hub.set_preflight_stand_in(Some(Arc::new(move |_, _, _| {
        if is_signed_in.load(Ordering::SeqCst) {
            Ok(PreflightAnswer::Found {
                catalog: catalog("gpt-5.4", "GPT-5.4"),
                account: Some(ambient_account("dev@example.com")),
            })
        } else {
            Ok(PreflightAnswer::NotLoggedIn)
        }
    })));
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    wait_answered(&hub, &key).await;

    let info = hub.machine_info().await.unwrap();
    assert_eq!(info.logins.len(), 1);
    assert_eq!(info.logins[0].agent, AgentKind::Codex);
    assert_eq!(info.logins[0].provider, ProviderName::from(ProviderName::LOCAL));
    assert_eq!(info.logins[0].identity.email.as_deref(), Some("dev@example.com"));

    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    assert!(matches!(
        client.current().snapshot().await.unwrap().for_new_chat(AgentKind::Codex, &ProviderName::LOCAL.into()),
        Resolved::Ready { .. }
    ));

    // Logging out on the machine clears the recorded machine login, forgets the cached catalog,
    // exposes Choices::Unavailable, and schedules an hourly re-check.
    signed_in.store(false, Ordering::SeqCst);
    assert_eq!(hub.refresh_model_catalog(key.clone()).await.unwrap(), RefreshOutcome::Started);
    waiting::task::until(Duration::from_secs(5), "signed-out preflight settled", || {
        matches!(hub.lookup_state(&key), Some(LookupState::Unavailable(_)))
    })
    .await;

    assert!(hub.machine_info().await.unwrap().logins.is_empty(), "signed-out preflight clears stale machine login");
    let records = hub.records_list().await.unwrap();
    assert!(
        !records.observations.iter().any(|o| matches!(o, Observation::ModelCatalog { list, .. } if *list == key)),
        "signed-out preflight forgets stale cached catalog"
    );
    let snapshot = client.current().snapshot().await.unwrap();
    assert!(matches!(
        snapshot.entry(&key).map(|entry| &entry.choices),
        Some(Choices::Unavailable { reason }) if reason.contains("not signed in on this machine")
    ));
    assert!(matches!(
        snapshot.for_new_chat(AgentKind::Codex, &ProviderName::LOCAL.into()),
        Resolved::Unavailable { reason, .. } if reason.contains("not signed in on this machine")
    ));
    assert!(
        hub.model_lists.next_due_at(&hub.observations, &HashSet::from([key.clone()])).is_some(),
        "signed-out ambient entry schedules an hourly re-check"
    );

    // Signing back in and refreshing restores both the catalog and the machine login.
    signed_in.store(true, Ordering::SeqCst);
    assert_eq!(hub.refresh_model_catalog(key.clone()).await.unwrap(), RefreshOutcome::Started);
    wait_answered(&hub, &key).await;
    assert_eq!(hub.machine_info().await.unwrap().logins.len(), 1);
}

#[tokio::test]
async fn hub_account_preflight_does_not_overwrite_machine_logins_and_unknown_provider_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let hub =
        hub_with_providers(dir.path(), false, Some("0.178.0"), vec![memory_provider("sandbox", per_workspace_env())]);
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| {
        Ok(PreflightAnswer::Found { catalog: catalog("acct", "Acct"), account: None })
    })));
    let account = hub
        .account_connect(AccountConnect {
            agent: AgentKind::Codex,
            token: LoginToken::new("tok"),
            name: "Work".into(),
            account: None,
        })
        .await
        .unwrap();
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let key = protocol::model::ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "sandbox".into(),
        account: Some(account.id),
        cli_version: Some(protocol::model::CliVersion::new("0.178.0")),
    };
    wait_answered(&hub, &key).await;
    assert!(hub.machine_info().await.unwrap().logins.is_empty());

    // Newer readings beat older ones, and a removed/missing provider is ignored cleanly.
    let store = store_of(&hub);
    let local = ProviderName::from(ProviderName::LOCAL);
    store.remember_provider_login(&local, AgentKind::Codex, &ambient_account("new@example.com"), 200).unwrap();
    store.remember_provider_login(&local, AgentKind::Codex, &ambient_account("old@example.com"), 100).unwrap();
    store
        .remember_provider_login(&ProviderName::from("gone"), AgentKind::Codex, &ambient_account("x@y.com"), 300)
        .unwrap();
    let logins = store.machine_logins().unwrap();
    assert_eq!(logins.len(), 1);
    assert_eq!(logins[0].identity.email.as_deref(), Some("new@example.com"));
}
