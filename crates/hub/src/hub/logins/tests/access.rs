use std::path::Path;
use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::event::{EventBody, FailureKind};
use protocol::model::{AgentKind, AgentSignIn, LoginToken};
use protocol::prompt::Prompt;
use protocol::worker::RenewAgentLogin;
use telemetry_sdk::testing::Logs;

use super::super::Plans;
use super::plans::Service;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_turn, hub_set_up_with_stand_in_workers, the_agent_says};
use crate::hub::tests::{described, offered_agent};
use crate::logins::plan_session;
use crate::store::SessionLogin;

pub(super) fn with_workers(dir: &Path, service: &Arc<Service>) -> (Arc<Hub>, Arc<Asked>) {
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    codex.login = None;
    codex.sign_in = Some(AgentSignIn::ChatGpt);
    hub_set_up_with_stand_in_workers(dir, |hub| {
        hub.agents = vec![offered_agent(codex)];
        hub.plans = Plans::new(service.clone());
    })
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
    assert_eq!(handed.supplied.expires_at_ms, Some(renewed.expires_at_ms));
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
        hub.renew_agent_login(
            chat.clone(),
            RenewAgentLogin { attempt: None, run, previous: LoginToken::new(token), can_reuse: true },
        )
    };

    assert_eq!(check("first").await.unwrap().token.as_str(), "first");
    let kept = hub.logins.plan(&account.id).unwrap();
    let mut near = kept.session.as_ref().clone();
    near.expires_at_ms = hub.now_ms() + 6 * 60_000;
    hub.logins.replace_plan(&account.id, &kept, near).unwrap();
    assert_eq!(check("first").await.unwrap().token.as_str(), "second");
    assert_eq!(check("second").await.unwrap().token.as_str(), "second");
    the_agent_says(&hub, &asked, &chat.id, []).await;
    let end = hub.session_get(chat.id.clone()).await.unwrap().last_seq;
    let history = hub.store.diagnostics(&chat.id, end, None).unwrap();
    let login = history.login(run).unwrap();
    assert_eq!(login.replacement_requests(), None, "a request without an attempt cannot count as zero");
    assert_eq!(login.coverage.replacement, diagnostics::CoverageLevel::Partial);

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
async fn a_renewal_refused_before_contacting_the_service_still_records_the_decision() {
    use protocol::event::diagnostic::{LoginError, Report};

    use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await.run;
    let request = RenewAgentLogin { attempt: Some(1), run, previous: LoginToken::new("first"), can_reuse: true };
    assert!(hub.renew_agent_login(chat.clone(), request).await.is_err());
    the_agent_says(&hub, &asked, &chat.id, []).await;
    // The agent has its answer before the hub records what it was.
    let failed = || {
        let end = hub.store.get_session(&chat.id).unwrap().session.last_seq;
        let history = hub.store.diagnostics(&chat.id, end, None).unwrap();
        history.failure().map(|failure| failure.entry.clone()).ok_or("nothing is recorded")
    };
    let failure = waiting::task::until_ok(waiting::LIMIT, failed).await;
    assert_eq!(failure.run, Some(run));
    assert!(matches!(
        failure.fact,
        diagnostics::Fact::Report(Report::CredentialFailed { attempt: 1, code: LoginError::Account, .. })
    ));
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
    failed_write(&hub, &asked, &chat, run).await;
    let renewed = hub.logins.plan(&account.id).unwrap().session.expires_at_ms;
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
    assert_eq!(replaced["attempt"], 1);
    assert!(replaced["supply"].as_u64().unwrap() > 1);
    assert_eq!(failed["agent"], agent.as_str());
    assert_eq!(failed["kind"], "Refused");
    let recorded = hub.store.read_events(&chat.id, protocol::model::Seq::FIRST, 100, u64::MAX, false).unwrap();
    verify_delivery(&recorded, run, ends, renewed);
    let event = recorded.iter().find(|e| matches!(e.body, EventBody::RequestFailed { .. })).unwrap();
    assert_eq!(failed["recorded_at_ms"], event.ts_ms);
    assert_eq!(failed["seq"], event.seq.get());
    for private in ["first", "second", "synthetic-refresh", "synthetic-hint", "private-prompt", "private-error"] {
        assert!(!logs.text().contains(private), "logged {private}");
    }
}

fn verify_delivery(events: &[protocol::event::SessionEvent], run: protocol::model::RunId, ends: i64, renewed: i64) {
    use diagnostics::{CoverageLevel, Entry, Fact, History};
    use protocol::event::diagnostic::{Completion, Report, Stage};
    let mut history = History::default();
    let entries = events.iter().filter_map(Entry::recorded).filter_map(|e| history.record(e)).collect::<Vec<_>>();
    let login = history.login(run).unwrap();
    assert_eq!(login.launch.unwrap().expires_at_ms, Some(ends));
    assert_eq!(login.last_supplied.unwrap().expires_at_ms, Some(renewed));
    assert!(login.last_sent.is_none());
    assert_eq!(login.coverage.helper, CoverageLevel::Unsupported);
    assert_eq!(login.coverage.replacement, CoverageLevel::Complete);
    assert!(entries.iter().any(|entry| entry.run == Some(run)
        && matches!(
            entry.fact,
            Fact::Report(Report::HelperCompleted {
                attempt: 1,
                supply: Some(id),
                stage: Stage::Write,
                result: Completion::Failed,
                ..
            }) if id == login.last_supplied.unwrap().supply
        )));
    assert!(entries.iter().any(|e| matches!(e.fact, Fact::RequestFailed { http_status: Some(400), .. })));
    assert!(entries.iter().any(|e| matches!(e.fact, Fact::Report(Report::PromptDispatched { .. }))));
    let details = entries.iter().map(|e| diagnostics::export::event(e, |ms| ms.to_string())).collect::<Vec<_>>();
    let text = serde_json::to_string(&details).unwrap();
    for word in ["private-prompt", "private-error", "second", "synthetic-refresh"] {
        assert!(!text.contains(word));
    }
}

async fn failed_write(hub: &Arc<Hub>, asked: &Asked, chat: &protocol::model::Session, run: protocol::model::RunId) {
    use protocol::event::diagnostic::{Completion, Report, Route, Stage};
    let report = |fact| EventBody::Diagnostic { fact: Box::new(fact) };
    let request = report(Report::CredentialRequested { attempt: 1, route: Route::Hub, can_reuse: Some(false) });
    the_agent_says(hub, asked, &chat.id, [request]).await;
    let replace = |attempt, token| RenewAgentLogin {
        attempt: Some(attempt),
        run,
        previous: LoginToken::new(token),
        can_reuse: false,
    };

    let answer = hub.renew_agent_login(chat.clone(), replace(1, "first")).await.unwrap();

    let mut refused = protocol::fixtures::request_failed("private-error", None);
    let EventBody::RequestFailed { failure, .. } = &mut refused else { unreachable!() };
    failure.kind = FailureKind::Refused;
    failure.http_status = Some(400);
    let write = report(Report::HelperCompleted {
        attempt: 1,
        supply: answer.supply,
        stage: Stage::Write,
        result: Completion::Failed,
        elapsed_ms: 50,
    });
    the_agent_says(hub, asked, &chat.id, [write, refused]).await;
    hub.stop_renewing_plans().await;
    assert!(hub.renew_agent_login(chat.clone(), replace(2, "second")).await.is_err());
}
