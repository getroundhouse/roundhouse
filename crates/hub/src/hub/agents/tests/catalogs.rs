use std::sync::Arc;
use std::time::Duration;

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::{AgentCatalogClient, Choices, RefreshOutcome};
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, Observation, Observed};

use super::preflight_key;
use crate::hub::tests::{described, hub_in, hub_in_again, hub_offering, store_of};
use crate::hub::{AgentOffer, Hub};

fn offered() -> ModelCatalog {
    ModelCatalog {
        offered: vec![protocol::fixtures::offer("orchard", "Orchard", &[Effort::Low], Effort::Low)],
        default_model: None,
    }
}

async fn listed(hub: &Hub, key: &ModelListKey) -> (Option<Observed<ModelCatalog>>, Option<ModelList>) {
    let records = hub.records_list().await.unwrap();
    let observed = records.observations.into_iter().find_map(|observation| {
        let Observation::ModelCatalog { list, catalog, .. } = observation else { return None };
        (list == *key).then_some(catalog)
    });
    (observed, records.model_lists.into_iter().find(|list| list.key == *key))
}

#[tokio::test]
async fn static_and_unknown_keys_cannot_be_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    let hub = hub_offering(
        dir.path(),
        vec![AgentOffer::static_models(described(), offered()), AgentOffer::discoverable(codex, None)],
    );
    let static_key = ModelListKey::Static { agent: AgentKind::Claude };
    assert!(matches!(hub.refresh_model_catalog(static_key).await.unwrap(), RefreshOutcome::Unavailable { .. }));
    let static_preflight = ModelListKey::Preflight {
        agent: AgentKind::Claude,
        provider: "missing".into(),
        account: None,
        cli_version: None,
    };
    let RefreshOutcome::Unavailable { reason } = hub.refresh_model_catalog(static_preflight).await.unwrap() else {
        panic!("expected Unavailable");
    };
    assert!(reason.contains("static"), "{reason}");
    let unknown_provider = ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "missing".into(),
        account: None,
        cli_version: None,
    };
    let RefreshOutcome::Unavailable { reason } = hub.refresh_model_catalog(unknown_provider).await.unwrap() else {
        panic!("expected Unavailable");
    };
    assert!(reason.contains("missing"), "{reason}");
    assert!(hub.records_list().await.unwrap().model_lists.is_empty());
}

#[tokio::test]
async fn what_an_agent_offered_is_kept_across_a_restart_and_serves_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let installed = super::pinning::preflight("sandbox", Some("0.170.0"));
    let hub = super::pinning::sandbox_hub(dir.path(), false, Some("0.170.0"));
    hub.publish_providers().await;
    hub.model_list_answered(&installed, offered()).await;
    hub.observations_written().await;
    drop(hub);

    let again = super::pinning::sandbox_hub(dir.path(), true, Some("0.170.0"));
    again.publish_providers().await;

    let (observed, list) = listed(&again, &installed).await;
    assert!(matches!(&observed, Some(Observed::AsOf { value, .. }) if *value == offered()), "{observed:?}");
    assert_eq!(list, None, "no list held");
    assert_eq!(again.model_catalog(installed.clone(), again.holding_observations().await).await.unwrap(), offered());
    let (observed, list) = listed(&again, &installed).await;
    assert_eq!(list.expect("held once asked for").lookup, ModelLookup::Answered, "not asked");
    assert!(matches!(&observed, Some(Observed::AsOf { value, .. }) if *value == offered()), "{observed:?}");
}

#[tokio::test]
async fn what_the_machine_s_own_cli_offered_serves_at_once_and_is_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let own = preflight_key(None);
    let hub = hub_in(dir.path());
    hub.model_list_answered(&own, offered()).await;
    hub.observations_written().await;
    drop(hub);
    let again = hub_in_again(dir.path());

    let catalog = again.model_catalog(own.clone(), again.holding_observations().await).await;

    assert_eq!(catalog.unwrap(), offered());
    let (observed, list) = listed(&again, &own).await;
    let list = list.expect("held once asked for");
    assert!(!matches!(list.lookup, ModelLookup::Answered), "asked again: {:?}", list.lookup);
    let meanwhile = matches!(&observed, Some(Observed::AsOf { value, .. }) if *value == offered());
    assert!(meanwhile, "what it offered before, meanwhile: {observed:?}");
}

#[tokio::test]
async fn switching_the_local_cli_forgets_only_that_agents_local_models() {
    use protocol::client::machines::ChooseLocalCli;
    use protocol::model::CliSource;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let local = preflight_key(None);
    let mut remote = local.clone();
    let mut other = local.clone();
    if let ModelListKey::Preflight { provider, .. } = &mut remote {
        *provider = "remote".into();
    }
    if let ModelListKey::Preflight { agent, .. } = &mut other {
        *agent = AgentKind::Antigravity;
    }
    for key in [&local, &remote, &other] {
        hub.model_list_answered(key, offered()).await;
    }
    let change = ChooseLocalCli { agent: local.agent(), source: CliSource::System };
    hub.choose_local_cli(change).await.unwrap();

    assert_eq!(listed(&hub, &local).await, (None, None));
    for kept in [&remote, &other] {
        assert!(listed(&hub, kept).await.0.is_some());
    }
}

#[tokio::test]
async fn letting_go_of_a_list_lets_go_of_what_was_offered_there() {
    let dir = tempfile::tempdir().unwrap();
    let (held, kept) = (preflight_key(Some("0.170.0")), preflight_key(Some("0.171.0")));
    let hub = hub_in(dir.path());
    hub.model_list_answered(&kept, offered()).await;
    hub.observations_written().await;
    drop(hub);
    let again = hub_in_again(dir.path());
    again.model_list_answered(&held, offered()).await;

    again.holding_observations().await.forget_model_lists(|_| true).await;

    assert_eq!(listed(&again, &held).await, (None, None));
    assert_eq!(listed(&again, &kept).await, (None, None), "the file's");
}

#[tokio::test]
async fn an_answer_that_lands_as_its_list_is_let_go_of_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let installed = preflight_key(Some("0.170.0"));
    let hub = hub_in(dir.path());
    hub.model_list_answered(&installed, offered()).await;
    let asked = hub.model_list_asking(&installed).await;
    let withdrawal = hub.holding_observations().await;
    let answer = tokio::spawn({
        let (hub, key) = (Arc::clone(&hub), installed.clone());
        async move { hub.model_list_settled(&key, asked, Ok(offered())).await }
    });
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let reader = tokio::spawn(client.current().snapshot());
    waiting::task::until(Duration::from_secs(5), "catalog read did not start", || hub.status().requests == 1).await;
    assert!(!answer.is_finished() && !reader.is_finished());

    withdrawal.forget_model_lists(|_| true).await;
    answer.await.unwrap();
    assert!(reader.await.unwrap().unwrap().entry(&installed).is_none());
    let again = hub.model_list_asking(&installed).await;
    // The old answer would also be too late if the same key had already been admitted again.
    hub.model_list_settled(&installed, asked, Ok(offered())).await;
    assert_eq!(client.current().snapshot().await.unwrap().entry(&installed).unwrap().choices.catalog(), None);
    assert_eq!(listed(&hub, &installed).await.0, None, "nothing kept of what it offered");
    let list = hub.model_list_held(&installed).expect("the list made since");
    assert_eq!((list.rev, list.lookup), (again, ModelLookup::Asking), "still asking");
}

#[tokio::test]
async fn even_an_unrecorded_withdrawal_clears_the_saved_choices() {
    let dir = tempfile::tempdir().unwrap();
    let key = preflight_key(None);
    let hub = hub_in(dir.path());
    hub.model_list_answered(&key, offered()).await;
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = client.current().watch().await.unwrap();
    assert!(watch.initial.entry(&key).is_some());

    store_of(&hub).refuse_revisions();
    hub.holding_observations().await.forget_model_lists(|_| true).await;
    store_of(&hub).give_revisions();

    let update = tokio::time::timeout(Duration::from_secs(5), watch.next()).await.unwrap().unwrap();
    assert!(
        matches!(update, rrpc::Update::Replace(list) if list.through == watch.initial.through && list.entry(&key).is_none())
    );
    hub.model_list_asking(&key).await;
    assert_eq!(client.current().snapshot().await.unwrap().entry(&key).unwrap().choices.catalog(), None);
}

#[tokio::test]
async fn an_answer_the_hub_couldnt_keep_leaves_its_list_failed() {
    let dir = tempfile::tempdir().unwrap();
    let installed = preflight_key(Some("0.170.0"));
    let hub = hub_in(dir.path());
    let asked = hub.model_list_asking(&installed).await;
    store_of(&hub).refuse_revisions();

    hub.model_list_settled(&installed, asked, Ok(offered())).await;

    let list = hub.model_list_held(&installed).expect("the list asked for");
    let ModelLookup::Failed { message } = &list.lookup else { panic!("not failed: {:?}", list.lookup) };
    assert!(message.contains("couldn't keep"), "{message}");
    store_of(&hub).give_revisions();
    assert_eq!(listed(&hub, &installed).await.0, None, "nothing kept of what it offered");
}

/// A lookup says what it found a moment before its job ends, and Retry in between asks again once the job has ended.
#[tokio::test]
async fn a_list_asked_again_as_its_failed_lookup_ends_is_asked_for_once_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let installed = preflight_key(Some("0.170.0"));
    let hub = hub_in(dir.path());
    let asked = hub.model_list_asking(&installed).await;
    let ending = hub.model_lookup_ending(&installed);
    hub.model_list_settled(&installed, asked, Err("logged out")).await;

    let again = hub.ensure_model_list(installed.clone(), true).await.unwrap();
    drop(ending);

    assert_eq!(again.lookup, ModelLookup::Asking);
    waiting::task::until(Duration::from_secs(5), "the agent asked again", || {
        hub.model_list_held(&installed).is_some_and(|list| list.rev > again.rev)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_quiet_catalog_withdraws_an_expired_login_and_drops_its_late_answer_on_reconnect() {
    use protocol::client::accounts::AccountConnect;
    use protocol::model::LoginToken;

    let clock = crate::clock::Clock::fixed(1_700_000_000_000);
    let mut config = crate::hub::doubles::in_memory_hub(clock.clone());
    let adapter = described();
    let agent = adapter.kind;
    config.agents = vec![AgentOffer::discoverable(adapter, None)];
    let hub = Hub::in_memory(config).await.unwrap();
    let connect = |account| AccountConnect { agent, token: LoginToken::new("synthetic"), name: "Work".into(), account };
    let account = hub.account_connect(connect(None)).await.unwrap();
    let key = ModelListKey::Preflight {
        agent,
        provider: "local".into(),
        account: Some(account.id.clone()),
        cli_version: None,
    };
    hub.model_list_answered(&key, offered()).await;
    let pending = hub.model_list_asking(&key).await;
    let end = account.held_login.unwrap().ends_at_ms.unwrap();
    clock.set(end - 50);
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = client.current().watch().await.unwrap();
    let entry = watch.initial.entry(&key).unwrap();
    assert_eq!(entry.choices, Choices::Refreshing { previous: Some(offered()) });
    clock.set(end);
    let update = tokio::time::timeout(Duration::from_secs(5), watch.next()).await.unwrap().unwrap();
    assert!(matches!(update, rrpc::Update::Replace(catalog) if catalog.entries.is_empty()));

    let renewed = AccountConnect { token: LoginToken::new("synthetic-replacement"), ..connect(Some(account.id)) };
    let login = hub.account_connect(renewed).await.unwrap();
    assert!(login.works_for(agent, end));
    let _again = hub.model_list_asking(&key).await;
    hub.model_list_settled(&key, pending, Ok(offered())).await;
    let catalog = client.current().snapshot().await.unwrap();
    let entry = catalog.entry(&key).unwrap();
    assert_eq!(entry.choices, Choices::Refreshing { previous: None });
}

#[tokio::test]
async fn static_agents_appear_directly_in_catalog_entries() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_offering(dir.path(), vec![AgentOffer::static_models(described(), offered())]);
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let catalog = client.current().snapshot().await.unwrap();
    assert_eq!(catalog.agents.len(), 1);
    let entry = catalog.entry(&ModelListKey::Static { agent: AgentKind::Claude }).unwrap();
    assert_eq!(entry.choices, Choices::Ready(offered()));
}
