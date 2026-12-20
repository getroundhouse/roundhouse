use std::path::Path;
use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::event::{EventBody, FailureKind};
use protocol::model::{AgentKind, AgentSignIn, LoginToken};
use protocol::prompt::Prompt;
use protocol::worker::RenewAgentLogin;
use telemetry::testing::Logs;

use super::super::Plans;
use super::plans::Service;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_turn, hub_whose_stand_ins_answer_first, the_agent_says};
use crate::hub::tests::described;
use crate::logins::plan_session;
use crate::store::SessionLogin;

pub(super) fn with_workers(dir: &Path, service: &Arc<Service>) -> (Arc<Hub>, Arc<Asked>) {
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    codex.login = None;
    codex.sign_in = Some(AgentSignIn::ChatGpt);
    let (mut hub, asked) = hub_whose_stand_ins_answer_first(dir, vec![codex], |_| None);
    Arc::get_mut(&mut hub).unwrap().plans = Plans::new(service.clone());
    (hub, asked)
}

#[tokio::test]
async fn refreshing_just_before_launch_gives_the_replacements_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = with_workers(dir.path(), &Arc::new(Service::default()));
    let mut plan = plan_session("issued", "first");
    plan.expires_at_ms = hub.now_ms() + 7 * 60_000;
    let account = hub.logins.connect_plan(AgentKind::Codex, None, plan, hub.now_ms()).unwrap().account;

    let handed = hub.login_for(AgentKind::Codex, SessionLogin::NoneYet).await.unwrap().unwrap();

    let renewed = hub.logins.plan(&account.id).unwrap().session;
    assert_eq!(handed.login.token.as_str(), "second");
    assert_eq!(handed.access_ends_at_ms, Some(renewed.expires_at_ms));
}

#[tokio::test]
async fn checking_a_runs_access_reuses_a_healthy_token_and_renews_before_the_next_interval() {
    let logs = Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = with_workers(dir.path(), &Arc::new(Service::default()));
    let mut plan = plan_session("issued", "first");
    plan.expires_at_ms = hub.now_ms() + 8 * 60_000;
    let agent = AgentKind::Codex;
    let account = hub.logins.connect_plan(agent, None, plan, hub.now_ms()).unwrap().account;
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    let chat = hub.session_create(workspace.id, agent, Settings::default(), None).await.unwrap();
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await.run;
    let chat = hub.session_get(chat.id).await.unwrap();
    let check = |token| {
        hub.renew_agent_login(chat.clone(), RenewAgentLogin { run, previous: LoginToken::new(token), can_reuse: true })
    };

    assert_eq!(check("first").await.unwrap().token.as_str(), "first");
    let kept = hub.logins.plan(&account.id).unwrap();
    let mut near = kept.session.as_ref().clone();
    near.expires_at_ms = hub.now_ms() + 6 * 60_000;
    hub.logins.replace_plan(&account.id, &kept, near).unwrap();
    assert_eq!(check("first").await.unwrap().token.as_str(), "second");
    assert_eq!(check("second").await.unwrap().token.as_str(), "second");

    let events = logs.events();
    let checks = events.iter().filter(|event| event["event"] == "login.plan_replacement");
    let changed = checks.map(|event| {
        assert_eq!(event["fields"]["can_reuse"], true);
        event["fields"]["changed"].as_bool().unwrap()
    });
    assert_eq!(changed.collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(events.iter().filter(|event| event["event"] == "login.plan_renewed").count(), 1);
}

#[tokio::test]
async fn the_log_dates_each_runs_access_and_failed_request_without_the_token_or_the_agents_words() {
    let logs = Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = with_workers(dir.path(), &Arc::new(Service::default()));
    let mut plan = plan_session("issued", "first");
    let ends = hub.now_ms() + 900_000;
    plan.expires_at_ms = ends;
    let agent = AgentKind::Codex;
    let account = hub.logins.connect_plan(agent, None, plan, hub.now_ms()).unwrap().account;
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    let chat = hub.session_create(workspace.id, agent, Settings::default(), None).await.unwrap();
    let spec = a_turn(&hub, &asked, &chat.id, Prompt::new("private-prompt"), None).await;
    let run = spec.run;
    let chat = hub.session_get(chat.id).await.unwrap();
    let replace = |token| RenewAgentLogin { run, previous: LoginToken::new(token), can_reuse: false };

    hub.renew_agent_login(chat.clone(), replace("first")).await.unwrap();
    let renewed = hub.logins.plan(&account.id).unwrap().session.expires_at_ms;
    let mut refused = protocol::fixtures::request_failed("private-error", None);
    let EventBody::RequestFailed { failure, .. } = &mut refused else { unreachable!() };
    failure.kind = FailureKind::Refused;
    the_agent_says(&hub, &asked, &chat.id, [refused]).await;
    hub.stop_renewing_plans().await;
    assert!(hub.renew_agent_login(chat.clone(), replace("second")).await.is_err());

    let events = logs.events();
    let fields = |name: &str| {
        let mut matching = events.iter().filter(|event| event["event"] == name);
        let event = matching.next().unwrap_or_else(|| panic!("missing {name}"));
        assert!(matching.next().is_none(), "more than one {name}");
        &event["fields"]
    };
    let launch = fields("login.plan_launch");
    let saved = fields("login.plan_renewed");
    let replaced = fields("login.plan_replacement");
    let failed = fields("session.request_failed");
    for event in [launch, saved, replaced] {
        assert_eq!(event["account_id"], account.id.as_str());
    }
    for event in [launch, replaced, failed, fields("login.plan_replacement_failed")] {
        assert_eq!(event["session_id"], chat.id.as_str());
        assert_eq!(event["run"], run.get());
    }
    assert_eq!(launch["expires_at_ms"], ends);
    assert_eq!(saved["previous_expires_at_ms"], ends);
    assert_eq!(saved["expires_at_ms"], renewed);
    assert_eq!(replaced["expires_at_ms"], renewed);
    assert_eq!(replaced["can_reuse"], false);
    assert_eq!(replaced["changed"], true);
    assert_eq!(failed["agent"], agent.as_str());
    assert_eq!(failed["kind"], "Refused");
    let recorded = hub.store.read_events(&chat.id, protocol::model::Seq::FIRST, 100, u64::MAX, false).unwrap();
    let event = recorded.iter().find(|e| matches!(e.body, EventBody::RequestFailed { .. })).unwrap();
    assert_eq!(failed["recorded_at_ms"], event.ts_ms);
    assert_eq!(failed["seq"], event.seq.get());
    for private in ["first", "second", "synthetic-refresh", "synthetic-hint", "private-prompt", "private-error"] {
        assert!(!logs.text().contains(private), "logged {private}");
    }
}
