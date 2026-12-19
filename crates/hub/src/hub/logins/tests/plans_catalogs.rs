use std::sync::Arc;

use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::account_sign_ins::AccountSignInEnded;
use protocol::client::agent_catalog::{AgentCatalogClient, DefaultLogin, RefreshOutcome};
use protocol::model::{AgentKind, LoginToken, ModelListKey, ModelLookup, ModelName, ModelService};

use super::super::sign_ins::Plans;
use super::plans::{Service, asking, discoverable, given, opening};
use crate::hub::tests::store_of;
use crate::hub::{Hub, ModelContext};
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
    assert_eq!(watching.initial.default_login(AgentKind::Codex), Some(&DefaultLogin::Account(account.id.clone())));
    assert!(service.requests.lock().is_empty());
    let agent = AgentKind::Codex;
    let key = ModelListKey::Direct { agent, service: ModelService::OpenAi, account: account.id };
    hub.reconcile_model_catalogs().await;
    let (description, resolved) =
        hub.agent_for(agent, ModelContext::Project { project: "other".into(), provider: None }).await.unwrap();

    assert_eq!(description.defaults(Some(&resolved)).model, Some(ModelName::named("orchard")));
    let current = choices.current().snapshot().await.unwrap();
    assert_eq!(current.entries.len(), 1);
    let shared = current.entry(&key).unwrap();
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
    let AccountSignInEnded::Connected { account: first_account } = hub.account_sign_in_finish(finish).await.unwrap()
    else {
        panic!("expected a login")
    };
    let mut other = plan_session("other-workspace", "other-access");
    other.expires_at_ms += hub.now_ms();
    let account = hub.logins.connect_plan(agent, None, other, hub.now_ms()).unwrap().account.id;

    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let chat = hub.session_create("w".into(), agent, Settings::default(), None).await.unwrap();
    assert_eq!(chat.model, ModelName::named("apple"));
    let first_key = ModelListKey::Direct { agent, service: ModelService::OpenAi, account: first_account.id };
    let second_key = ModelListKey::Direct { agent, service: ModelService::OpenAi, account: account.clone() };
    let pending = hub.model_list_asking(&first_key).await;
    hub.session_assign_account(SessionAssignAccount { id: chat.id.clone(), account, force: false }).await.unwrap();
    let (selected_desc, selected_models) = hub.agent_for(agent, ModelContext::Session(chat.id)).await.unwrap();
    hub.model_list_settled(&first_key, pending, Ok(catalog("pear").unwrap())).await;
    let client = hub.seven_for_test("phone", tokio::runtime::Handle::current());
    let current = AgentCatalogClient::new(client).current().snapshot().await.unwrap();
    let offered = |key| current.entry(key).unwrap().choices.catalog().unwrap().offered[0].model.clone();
    assert_eq!(offered(&first_key), ModelName::named("pear"));
    assert_eq!(offered(&second_key), ModelName::named("plum"));
    let (default_desc, default_models) = hub.agent_for(agent, ModelContext::Workspace("w".into())).await.unwrap();
    assert_eq!(selected_desc.defaults(Some(&selected_models)).model, Some(ModelName::named("plum")));
    assert_eq!(default_desc.defaults(Some(&default_models)).model, Some(ModelName::named("pear")));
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
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };
    assert!(hub.store.list_projects().unwrap().is_empty());

    let key = ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: account.id };
    assert_eq!(hub.refresh_model_catalog(key.clone()).await.unwrap(), RefreshOutcome::Started);
    waiting::task::until(std::time::Duration::from_secs(5), "an empty answer", || {
        hub.model_list_held(&key).is_some_and(|list| list.lookup == ModelLookup::Answered)
    })
    .await;
    let client = hub.seven_for_test("phone", tokio::runtime::Handle::current());
    let current = AgentCatalogClient::new(client).current().snapshot().await.unwrap();
    let entry = current.entry(&key).unwrap();
    assert_eq!(entry.choices.catalog(), Some(&ModelCatalog::default()));
    assert_eq!(service.requests.lock().len(), 1);
}
