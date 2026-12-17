use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::account_sign_ins::AccountSignInEnded;
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::model::{AgentKind, LoginToken, ModelListKey, ModelLookup, ModelName, ModelService};

use super::super::sign_ins::Plans;
use super::plans::{Service, asking, discoverable, given, opening};
use crate::hub::Hub;
use crate::hub::tests::store_of;
use crate::logins::plan_session;

#[tokio::test]
async fn a_plan_has_one_catalog_across_projects_even_without_a_default_provider() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let offer = protocol::fixtures::offer("orchard", "Orchard", &[Effort::Low], Effort::Low);
    service.replies.lock().push_back(Ok(ModelCatalog { offered: vec![offer], default_model: None }));
    let hub = given(dir.path(), &service);
    *hub.providers.write() = Arc::new(crate::provider_set::tests::loaded(dir.path(), Some("{".into())));
    assert!(hub.providers().for_new_workspace().is_err());
    store_of(&hub).add_project(&"other".into(), &"repo-other".into(), "example", "/other", hub.now_ms()).unwrap();
    let (_, finish) = opening(&hub, asking()).await;
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };

    let client = hub.seven_for_test("phone", tokio::runtime::Handle::current());
    let choices = AgentCatalogClient::new(client);
    let watching = choices.current().watch().await.unwrap();
    assert!(watching.initial.entries.is_empty());
    assert!(service.requests.lock().is_empty());
    let agent = AgentKind::Codex;
    let target = ModelTarget::Project("r".into());
    let first = hub.models_for(ModelsFor { agent, target, again: false }).await.unwrap();
    let target = ModelTarget::Repository { project: "other".into(), repository: "repo-other".into() };
    let other = hub.models_for(ModelsFor { agent, target: target.clone(), again: false }).await.unwrap();
    let models = hub.agent_for(agent, target).await.unwrap();

    assert_eq!(first.key, ModelListKey::Direct { agent, service: ModelService::OpenAi, account: account.id });
    assert_eq!(other.key, first.key);
    assert_eq!(models.defaults().model, Some(ModelName::named("orchard")));
    let current = choices.current().snapshot().await.unwrap();
    assert_eq!(current.entries.len(), 1);
    let shared = current.entry(&first.key).unwrap();
    assert!(shared.since <= first.rev && shared.since <= other.rev);
    assert_eq!(shared.choices.catalog().unwrap().offered[0].label, "Orchard");
    assert_eq!(service.requests.lock().len(), 1);
}

#[tokio::test]
async fn a_chats_plan_and_the_default_plan_get_separate_catalogs_for_the_same_workspace() {
    use protocol::capability::settings::Settings;
    use protocol::client::sessions::SessionAssignAccount;

    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let catalog = |model| {
        let offer = protocol::fixtures::offer(model, model, &[Effort::Low], Effort::Low);
        Ok(ModelCatalog { offered: vec![offer], default_model: None })
    };
    service.replies.lock().extend([catalog("apple"), catalog("plum")]);
    let hub = given(dir.path(), &service);
    let agent = AgentKind::Codex;
    let (_, finish) = opening(&hub, asking()).await;
    hub.account_sign_in_finish(finish).await.unwrap();
    let mut other = plan_session("other-workspace", "other-access");
    other.expires_at_ms += hub.now_ms();
    let account = hub.logins.connect_plan(agent, None, other, hub.now_ms()).unwrap().account.id;

    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let chat = hub.session_create("w".into(), agent, Settings::default(), None).await.unwrap();
    assert_eq!(chat.model, ModelName::named("apple"));
    let target = ModelTarget::Session(chat.id.clone());
    let first = hub.models_for(ModelsFor { agent, target: target.clone(), again: false }).await.unwrap();
    let pending = hub.model_list_asking(&first.key).await;
    hub.session_assign_account(SessionAssignAccount { id: chat.id.clone(), account, force: false }).await.unwrap();
    let selected = hub.agent_for(agent, ModelTarget::Session(chat.id)).await.unwrap();
    let second = hub.models_for(ModelsFor { agent, target, again: false }).await.unwrap();
    assert_ne!(first.key, second.key);
    hub.model_list_settled(&first.key, pending, Ok(catalog("pear").unwrap())).await;
    let client = hub.seven_for_test("phone", tokio::runtime::Handle::current());
    let current = AgentCatalogClient::new(client).current().snapshot().await.unwrap();
    let offered = |key| current.entry(key).unwrap().choices.catalog().unwrap().offered[0].model.clone();
    assert_eq!(offered(&first.key), ModelName::named("pear"));
    assert_eq!(offered(&second.key), ModelName::named("plum"));
    let default = hub.agent_for(agent, ModelTarget::Workspace("w".into())).await.unwrap();
    assert_eq!(selected.defaults().model, Some(ModelName::named("plum")));
    assert_eq!(default.defaults().model, Some(ModelName::named("pear")));
    assert_eq!(*service.requests.lock(), [LoginToken::new("first"), LoginToken::new("other-access")]);
}

#[tokio::test]
async fn a_connected_plan_can_answer_before_the_first_checkout() {
    let mut config = crate::hub::doubles::in_memory_hub(crate::clock::Clock::fixed(1_700_000_000_000));
    config.agents = vec![discoverable()];
    let mut hub = Hub::in_memory(config).await.unwrap();
    let service = Arc::new(Service::default());
    Arc::get_mut(&mut hub).unwrap().plans = Plans::new(service.clone());
    service.replies.lock().push_back(Ok(ModelCatalog::default()));
    let (_, finish) = opening(&hub, asking()).await;
    hub.account_sign_in_finish(finish).await.unwrap();
    assert!(hub.project_list().await.unwrap().projects.is_empty());

    let agent = AgentKind::Codex;
    let target = ModelTarget::Project("no-checkout".into());
    let list = hub.models_for(ModelsFor { agent, target, again: false }).await.unwrap();
    waiting::task::until(std::time::Duration::from_secs(5), "an empty answer", || {
        hub.model_list_held(&list.key).is_some_and(|list| list.lookup == ModelLookup::Answered)
    })
    .await;
    let client = hub.seven_for_test("phone", tokio::runtime::Handle::current());
    let current = AgentCatalogClient::new(client).current().snapshot().await.unwrap();
    let entry = current.entry(&list.key).unwrap();
    assert_eq!(entry.choices.catalog(), Some(&ModelCatalog::default()));
    assert_eq!(service.requests.lock().len(), 1);
}
