use std::sync::Arc;
use std::time::Duration;

use protocol::capability::settings::{Effort, ModelCatalog, Models};
use protocol::client::ErrorCode;
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::model::{ModelList, ModelListKey, ModelLookup, Observation, Observed};

use super::preflight_key;
use crate::hub::Hub;
use crate::hub::tests::{described, hub_describing, hub_in, hub_in_again, store_of};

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
async fn a_repository_from_another_project_is_refused_before_publishing_a_model_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = described();
    adapter.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    let agent = adapter.kind;
    let hub = hub_describing(dir.path(), vec![adapter]);
    store_of(&hub).add_project(&"other".into(), &"repo-other".into(), "other", "/other", hub.now_ms()).unwrap();
    let target = ModelTarget::Repository { project: "r".into(), repository: "repo-other".into() };

    let result = hub.models_for(ModelsFor { agent, target, again: false }).await;

    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    assert!(hub.records_list().await.unwrap().model_lists.is_empty());
}

#[tokio::test]
async fn what_an_agent_offered_is_kept_across_a_restart_and_serves_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let installed = preflight_key(Some("0.170.0"));
    let hub = hub_in(dir.path());
    hub.model_list_answered(&installed, offered()).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    let (observed, list) = listed(&again, &installed).await;
    assert!(matches!(&observed, Some(Observed::AsOf { value, .. }) if *value == offered()), "{observed:?}");
    assert_eq!(list, None, "no list held");
    assert_eq!(again.model_catalog(installed.clone()).await.unwrap(), offered());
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

    let catalog = again.model_catalog(own.clone()).await;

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
    use protocol::model::{AgentKind, CliSource};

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

    again.forget_model_lists(|_| true).await;

    assert_eq!(listed(&again, &held).await, (None, None));
    assert_eq!(listed(&again, &kept).await, (None, None), "the file's");
}

#[tokio::test]
async fn an_answer_that_lands_as_its_list_is_let_go_of_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let installed = preflight_key(Some("0.170.0"));
    let hub = hub_in(dir.path());
    let asked = hub.model_list_asking(&installed).await;
    // A change to an observation under way, which the answer waits behind.
    let under_way = hub.holding_observations().await;
    let answer = tokio::spawn({
        let (hub, key) = (Arc::clone(&hub), installed.clone());
        async move { hub.model_list_settled(&key, asked, Ok(offered())).await }
    });
    // It runs up to the lock it waits for, on the test's one thread.
    tokio::task::yield_now().await;
    let forgetting = tokio::spawn({
        let hub = Arc::clone(&hub);
        async move { hub.forget_model_lists(|_| true).await }
    });
    waiting::task::until(Duration::from_secs(5), "the list let go of", || hub.model_list_held(&installed).is_none())
        .await;
    let again = hub.model_list_asking(&installed).await;

    drop(under_way);
    answer.await.unwrap();
    forgetting.await.unwrap();

    assert_eq!(listed(&hub, &installed).await.0, None, "nothing kept of what it offered");
    let list = hub.model_list_held(&installed).expect("the list made since");
    assert_eq!((list.rev, list.lookup), (again, ModelLookup::Asking), "still asking");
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
