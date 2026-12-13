use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::capability::settings::{Effort, ModelCatalog, Models};
use protocol::client::account_sign_ins::{
    AccountSignInEnded, AccountSignInFinish, AccountSignInReturned, AccountSignInStart,
};
use protocol::client::accounts::AccountConnect;
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::model::{AgentKind, AgentSignIn, LoginToken, ModelListKey, ModelLookup, ModelName, ModelService};
use tool_sign_in::chatgpt::{Error, ModelError, Pending, Session};
use tool_sign_in::{Failure, Returned};
use url::Url;

use super::super::sign_ins::{PlanService, Plans};
use crate::hub::Hub;
use crate::hub::tests::{described, hub_describing, store_of};
use crate::logins::plan_session;
use crate::store::SessionLogin;

#[derive(Default)]
struct Service {
    approvals: AtomicUsize,
    refreshes: AtomicUsize,
    renew_after: Option<waiting::Gate>,
    revoked: Mutex<Vec<Session>>,
    requests: Mutex<Vec<LoginToken>>,
    replies: Mutex<VecDeque<Result<ModelCatalog, ModelError>>>,
    decline: bool,
    expired: bool,
}

#[async_trait]
impl PlanService for Service {
    async fn finish(&self, _: Pending, _: Returned, now: i64) -> Result<Session, Error> {
        let mut session = plan_session("issued", "first");
        session.expires_at_ms = if self.expired { now + 1_000 } else { now + 3_600_000 };
        if self.approvals.fetch_add(1, Ordering::Relaxed) == 0 && self.decline {
            return Err(Error::NoPermission(session.registration));
        }
        Ok(session)
    }

    async fn renew(&self, old: &Session, now: i64) -> Result<Session, Error> {
        self.refreshes.fetch_add(1, Ordering::Relaxed);
        if let Some(gate) = &self.renew_after {
            gate.opened().await;
        }
        if self.expired {
            return Err(Error::Expired);
        }
        assert_eq!(old.access.as_str(), "first");
        let mut session = plan_session("issued", "second");
        session.expires_at_ms = now + 3_600_000;
        Ok(session)
    }

    async fn models(&self, access: &LoginToken) -> Result<ModelCatalog, ModelError> {
        self.requests.lock().push(access.clone());
        self.replies.lock().pop_front().expect("unexpected catalog request")
    }

    async fn revoke(&self, session: &Session) -> Result<(), Error> {
        self.revoked.lock().push(session.clone());
        Ok(())
    }
}

fn given(dir: &Path, service: &Arc<Service>) -> Arc<Hub> {
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    codex.login = None;
    codex.sign_in = Some(AgentSignIn::ChatGpt);
    codex.capabilities.settings.models = Some(Models::Discoverable { direct: Some(ModelService::OpenAi) });
    let mut hub = hub_describing(dir, vec![codex]);
    let configured = Arc::get_mut(&mut hub).unwrap();
    configured.plans = Plans::new(service.clone());
    configured.model_preflight = Arc::new(crate::hub::doubles::NoPreflight);
    hub
}

fn asking() -> AccountSignInStart {
    AccountSignInStart { id: "attempt".into(), agent: AgentKind::Codex, account: None, port: 17867 }
}

async fn opening(hub: &Hub, start: AccountSignInStart) -> (Url, AccountSignInFinish) {
    let begun = hub.account_sign_in_start(start.clone()).await.unwrap();
    assert_eq!(hub.account_sign_in_start(start.clone()).await.unwrap(), begun);
    let url = Url::parse(begun.page.as_str()).unwrap();
    let (_, state) = url.query_pairs().find(|(k, _)| k == "state").unwrap();
    let returned = AccountSignInReturned::new(format!("state={state}&code=example&client_id=issued"));
    (url, AccountSignInFinish { id: start.id, returned })
}

#[tokio::test]
async fn a_callback_has_to_belong_to_this_attempt_and_the_person_has_to_grant_plan_access() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service { decline: true, ..Service::default() });
    let hub = given(dir.path(), &service);
    let pasted = AccountConnect {
        agent: AgentKind::Codex,
        token: LoginToken::new("made-up"),
        name: "Work".into(),
        account: None,
    };
    assert!(hub.account_connect(pasted).await.is_err());
    let (first, finish) = opening(&hub, asking()).await;
    let wrong = AccountSignInFinish { returned: AccountSignInReturned::new("state=another&code=x"), ..finish.clone() };
    assert!(hub.account_sign_in_finish(wrong).await.is_err());
    assert_eq!(service.approvals.load(Ordering::Relaxed), 0);
    assert_eq!(hub.account_sign_in_finish(finish.clone()).await.unwrap(), AccountSignInEnded::Declined);
    assert!(hub.login_for(AgentKind::Codex, SessionLogin::NoneYet).await.unwrap().is_none());
    let (again, retry) = opening(&hub, asking()).await;
    let param = |url: &Url, name: &str| url.query_pairs().find(|(key, _)| key == name).unwrap().1.into_owned();
    assert_eq!(param(&first, "ext_agent_host_id"), param(&again, "ext_agent_host_id"));
    assert_eq!(param(&again, "prompt"), "consent");
    assert_eq!(param(&again, "client_id"), "issued");
    assert!(hub.account_sign_in_finish(finish).await.is_err());
    hub.account_sign_in_cancel(&retry.id);
    assert!(hub.account_sign_in_finish(retry).await.is_err());
    assert_eq!(service.approvals.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn two_workers_refused_the_same_token_share_its_replacement_and_disconnect_revokes_the_latest_session() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    let result = hub.account_sign_in_finish(finish.clone()).await.unwrap();
    assert_eq!(hub.account_sign_in_finish(finish).await.unwrap(), result);
    assert_eq!(service.approvals.load(Ordering::Relaxed), 1);
    let AccountSignInEnded::Connected { account } = result else { panic!("expected a login") };
    let id = account.id;
    let refused = || hub.plan_access(id.clone(), Some(LoginToken::new("first")));
    let (a, b) = tokio::join!(refused(), refused());
    assert_eq!(a.unwrap().token.as_str(), "second");
    assert_eq!(b.unwrap().token.as_str(), "second");
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
    let handed = hub.login_for(AgentKind::Codex, SessionLogin::NoneYet).await.unwrap().unwrap();
    assert_eq!(handed.login.token.as_str(), "second");
    hub.account_disconnect(id.clone()).await.unwrap();
    assert!(refused().await.is_err());
    assert!(hub.login_for(AgentKind::Codex, SessionLogin::NoneYet).await.is_err());
    assert_eq!(service.revoked.lock()[0].access.as_str(), "second");
    let (again, _) = opening(&hub, AccountSignInStart { id: "new".into(), account: Some(id), ..asking() }).await;
    assert!(again.query_pairs().any(|(k, v)| k == "client_id" && v == "issued"));
    assert!(!again.query_pairs().any(|(k, _)| k == "id_token_hint"));
}

#[tokio::test]
async fn shutdown_waits_for_a_catalogs_token_renewal_to_be_saved_and_refuses_another() {
    let dir = tempfile::tempdir().unwrap();
    let gate = waiting::Gate::closed();
    let service = Arc::new(Service { renew_after: Some(gate.clone()), ..Service::default() });
    service.replies.lock().push_back(Err(ModelError::AccessRefused));
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };
    let ask = ModelsFor { agent: AgentKind::Codex, target: ModelTarget::Project("r".into()), again: false };
    hub.models_for(ask).await.unwrap();
    let limit = std::time::Duration::from_secs(5);
    waiting::task::until(limit, "the renewal to start", || service.refreshes.load(Ordering::Relaxed) == 1).await;

    let stopping = tokio::spawn({
        let hub = Arc::clone(&hub);
        async move { hub.stop().await }
    });
    waiting::task::until(limit, "shutdown to reach the renewal", || {
        stopping.is_finished() || hub.plans.renewals_stopped.try_read().is_err()
    })
    .await;
    assert!(!stopping.is_finished(), "the hub stopped during token rotation");
    gate.open();
    stopping.await.unwrap();

    let saved = hub.logins.plan(&account.id).unwrap();
    assert_eq!(serde_json::to_value(saved.session).unwrap()["refresh"], "synthetic-refresh-second");
    assert!(hub.plan_access(account.id, Some(LoginToken::new("second"))).await.is_err());
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_launch_renews_before_expiry_and_cannot_fall_back_after_a_terminal_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service { expired: true, ..Service::default() });
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    let result = hub.account_sign_in_finish(finish.clone()).await.unwrap();
    let AccountSignInEnded::Connected { account } = result else { panic!("expected a login") };
    for _ in 0..2 {
        assert!(hub.login_for(AgentKind::Codex, SessionLogin::NoneYet).await.is_err());
    }
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
    assert!(hub.account_sign_in_finish(finish).await.is_err());
    assert!(hub.login_for(AgentKind::Codex, SessionLogin::Hub(account.id)).await.is_err());
    assert!(hub.login_for(AgentKind::Codex, SessionLogin::Ambient).await.unwrap().is_none());
}

#[tokio::test]
async fn the_worker_can_renew_only_the_login_on_the_recorded_run_in_its_workspace() {
    use protocol::model::RunId;
    use protocol::worker::{AskReply, RenewAgentLogin, WorkerAsk};

    use crate::hub::stand_in_workers::{a_turn, hub_whose_stand_ins_answer_first};

    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    codex.login = None;
    codex.sign_in = Some(AgentSignIn::ChatGpt);
    let (mut hub, asked) = hub_whose_stand_ins_answer_first(dir.path(), vec![codex], |_| None);
    Arc::get_mut(&mut hub).unwrap().plans = Plans::new(service.clone());
    let (_, finish) = opening(&hub, asking()).await;
    hub.account_sign_in_finish(finish).await.unwrap();
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    let chat = hub
        .session_create(
            workspace.id.clone(),
            AgentKind::Codex,
            protocol::capability::settings::Settings::default(),
            None,
        )
        .await
        .unwrap();
    let spec = a_turn(&hub, &asked, &chat.id, protocol::prompt::Prompt::new("go"), None).await;
    assert_eq!(spec.login.unwrap().token.as_str(), "first");
    let link = crate::hub::tests::stand_in_worker(&hub);
    let renew = |run| WorkerAsk::RenewAgentLogin(RenewAgentLogin { run, refused: LoginToken::new("first") });
    assert!(hub.answer_ask(&"elsewhere".into(), &link, chat.id.clone(), renew(spec.run)).await.is_err());
    assert!(hub.answer_ask(&workspace.id, &link, chat.id.clone(), renew(RunId::new(999))).await.is_err());
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 0);
    let answer = hub.answer_ask(&workspace.id, &link, chat.id, renew(spec.run)).await.unwrap();
    let AskReply::AgentLogin(login) = answer else { panic!("expected access") };
    assert_eq!(login.token.as_str(), "second");
}

#[tokio::test]
async fn a_plan_has_one_catalog_across_projects_even_without_a_default_provider() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let offer = protocol::fixtures::offer("orchard", "Orchard", &[Effort::Low], Effort::Low);
    service.replies.lock().push_back(Ok(ModelCatalog { offered: vec![offer], default_model: None }));
    let mut hub = given(dir.path(), &service);
    Arc::get_mut(&mut hub).unwrap().providers = crate::provider_set::tests::loaded(dir.path(), Some("{".into()));
    assert!(hub.providers.for_new_workspace().is_err());
    store_of(&hub).add_project(&"other".into(), &"repo-other".into(), "example", "/other", hub.now_ms()).unwrap();
    let (_, finish) = opening(&hub, asking()).await;
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };

    let agent = AgentKind::Codex;
    let target = ModelTarget::Project("r".into());
    let first = hub.models_for(ModelsFor { agent, target, again: false }).await.unwrap();
    let target = ModelTarget::Repository { project: "other".into(), repository: "repo-other".into() };
    let other = hub.models_for(ModelsFor { agent, target: target.clone(), again: false }).await.unwrap();
    let models = hub.agent_for(agent, target).await.unwrap();

    assert_eq!(first.key, ModelListKey::Direct { agent, service: ModelService::OpenAi, account: account.id });
    assert_eq!(other.key, first.key);
    assert_eq!(models.defaults().model, Some(ModelName::named("orchard")));
    assert_eq!(service.requests.lock().len(), 1);
}

#[tokio::test]
async fn a_cache_hit_needs_an_eligible_account_but_never_renews_its_access_token() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service { expired: true, ..Service::default() });
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };
    let agent = AgentKind::Codex;
    let key = ModelListKey::Direct { agent, service: ModelService::OpenAi, account: account.id };
    let offer = protocol::fixtures::offer("orchard", "Orchard", &[Effort::Low], Effort::Low);
    let catalog = ModelCatalog { offered: vec![offer], default_model: None };
    hub.model_list_answered(&key, catalog.clone()).await;
    let target = ModelTarget::Project("r".into());

    let models = hub.agent_for(agent, target.clone()).await.unwrap();
    assert_eq!(models.defaults().model, Some(ModelName::named("orchard")));
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 0);
    hub.models_for(ModelsFor { agent, target: target.clone(), again: true }).await.unwrap();
    waiting::task::until(std::time::Duration::from_secs(5), "the expired plan's catalog removed", || {
        hub.model_list_held(&key).is_none() && !hub.observations.keeps::<crate::hub::observations::ModelCatalog>(&key)
    })
    .await;
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
    hub.model_list_answered(&key, catalog).await;
    assert!(hub.agent_for(agent, target).await.is_err());
    assert!(service.requests.lock().is_empty());
}

#[tokio::test]
async fn the_picker_and_launch_share_the_plans_models_without_preflight_even_after_a_failed_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let offer = protocol::fixtures::offer("orchard", "Orchard", &[Effort::Low, Effort::High], Effort::High);
    let catalog = ModelCatalog { offered: vec![offer], default_model: None };
    let busy = Failure::Busy { host: "models.example".into(), status: 503 };
    let mut refreshed = catalog.clone();
    refreshed.offered[0].default_effort = Some(Effort::Low);
    service.replies.lock().extend([Err(ModelError::AccessRefused), Ok(catalog), Err(busy.into()), Ok(refreshed)]);
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    let AccountSignInEnded::Connected { account } = hub.account_sign_in_finish(finish).await.unwrap() else {
        panic!("expected a login")
    };
    let agent = AgentKind::Codex;
    let ask = |again| hub.models_for(ModelsFor { agent, target: ModelTarget::Project("r".into()), again });
    let for_launch = || hub.agent_for(agent, ModelTarget::Workspace("w".into()));

    let list = ask(false).await.unwrap();
    assert_eq!(list.key.account(), Some(&account.id));
    let defaults = for_launch().await.unwrap().defaults();
    assert_eq!(defaults.model, Some(ModelName::named("orchard")));
    assert_eq!(defaults.effort, Some(Effort::High));
    assert_eq!(ask(false).await.unwrap().lookup, ModelLookup::Answered);
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
    assert_eq!(*service.requests.lock(), [LoginToken::new("first"), LoginToken::new("second")]);

    ask(true).await.unwrap();
    assert_eq!(for_launch().await.unwrap().defaults(), defaults);
    let ModelLookup::Failed { message } = ask(false).await.unwrap().lookup else { panic!("expected a failure") };
    assert!(message.contains("503"), "{message}");
    ask(true).await.unwrap();
    assert_eq!(for_launch().await.unwrap().defaults().effort, Some(Effort::Low));
    assert_eq!(ask(false).await.unwrap().lookup, ModelLookup::Answered);
    assert_eq!(service.requests.lock().len(), 4);
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_second_refusal_stops_discovery_on_the_selected_plan() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    service.replies.lock().extend([Err(ModelError::AccessRefused), Err(ModelError::AccessRefused)]);
    let hub = given(dir.path(), &service);
    let (_, finish) = opening(&hub, asking()).await;
    hub.account_sign_in_finish(finish).await.unwrap();
    let failure = hub.agent_for(AgentKind::Codex, ModelTarget::Project("r".into())).await.unwrap_err();
    assert!(failure.message == ModelError::AccessRefused.to_string(), "{failure:?}");
    assert_eq!(service.refreshes.load(Ordering::Relaxed), 1);
    assert_eq!(service.requests.lock().len(), 2);
}

#[tokio::test]
async fn signing_in_alone_doesnt_say_the_service_can_answer_the_agents_model_question() {
    let dir = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    let mut hub = given(dir.path(), &service);
    let agent = &mut Arc::get_mut(&mut hub).unwrap().agents[0];
    agent.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    let (_, finish) = opening(&hub, asking()).await;
    hub.account_sign_in_finish(finish).await.unwrap();
    let failure = hub.agent_for(AgentKind::Codex, ModelTarget::Project("r".into())).await.unwrap_err();
    assert!(failure.message.contains("no model preflight"), "{failure:?}");
    assert!(service.requests.lock().is_empty());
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
    hub.session_assign_account(SessionAssignAccount { id: chat.id.clone(), account, force: false }).await.unwrap();
    let selected = hub.agent_for(agent, ModelTarget::Session(chat.id)).await.unwrap();
    let default = hub.agent_for(agent, ModelTarget::Workspace("w".into())).await.unwrap();
    assert_eq!(selected.defaults().model, Some(ModelName::named("plum")));
    assert_eq!(default.defaults().model, Some(ModelName::named("apple")));
    assert_eq!(*service.requests.lock(), [LoginToken::new("first"), LoginToken::new("other-access")]);
}
