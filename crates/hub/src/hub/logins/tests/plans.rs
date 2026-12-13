use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::client::account_sign_ins::{
    AccountSignInEnded, AccountSignInFinish, AccountSignInReturned, AccountSignInStart,
};
use protocol::client::accounts::AccountConnect;
use protocol::model::{AgentKind, AgentSignIn, LoginToken};
use tool_sign_in::Returned;
use tool_sign_in::chatgpt::{Error, Pending, Session};
use url::Url;

use super::super::sign_ins::{Issuer, Plans};
use crate::hub::Hub;
use crate::hub::tests::{described, hub_describing};
use crate::logins::plan_session;
use crate::store::SessionLogin;

#[derive(Default)]
struct Service {
    approvals: AtomicUsize,
    refreshes: AtomicUsize,
    revoked: Mutex<Vec<Session>>,
    decline: bool,
    expired: bool,
}

#[async_trait]
impl Issuer for Service {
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
        if self.expired {
            return Err(Error::Expired);
        }
        assert_eq!(old.access.as_str(), "first");
        let mut session = plan_session("issued", "second");
        session.expires_at_ms = now + 3_600_000;
        Ok(session)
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
    let mut hub = hub_describing(dir, vec![codex]);
    Arc::get_mut(&mut hub).unwrap().plans = Plans::new(service.clone());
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
