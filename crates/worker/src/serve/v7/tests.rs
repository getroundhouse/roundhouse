use std::path::{Path, PathBuf};
use std::sync::Arc;

use agents_managed::AgentClis;
use protocol::model::{AgentKind, AgentLogin, CliSource, LoginToken, ModelName};
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::{Admission, Delivery, Response};
use rrpc_jobs::{Cancellation, Job, Phase, Refusal, Report, Status};
use tokio::sync::watch;

use super::super::tests::config;
use super::super::{Config, State};
use super::preflight::PreflightJobs;

#[cfg(unix)]
fn program(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    process::testing::write_program(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    path
}

#[cfg(unix)]
fn fake_codex(dir: &Path, body: &str) -> AgentClis {
    AgentClis::new(None, None, Some(program(dir, "fake-codex", body)), None)
}

fn jobs(dir: &Path, clis: AgentClis) -> Arc<PreflightJobs> {
    let config = Config { clis, ..config(dir) };
    Arc::new(PreflightJobs::new(Arc::new(State::new(config, watch::channel(None).1))))
}

fn request(agent: AgentKind) -> ModelDiscoveryRequest {
    ModelDiscoveryRequest { agent, cli_source: CliSource::Managed, login: None, timeout_ms: 10_000 }
}

fn decode_report(bytes: &[u8]) -> Status<ModelDiscovery> {
    let report: Report = rrpc::decode(bytes).unwrap();
    rrpc::decode(&report.payload).unwrap()
}

async fn finish_phase(feed: super::preflight::StatusFeed) -> Phase<ModelDiscoveryProgress, ModelDiscoveryOutcome> {
    let Admission::Accepted(feed) = feed else { panic!("expected feed") };
    let Response::Feed { initial, mut next, .. } = feed.response().unwrap() else { panic!("expected response feed") };
    let mut last = decode_report(&initial);
    while last.phase.active() {
        let source = next.as_mut().expect("active job should follow");
        let delivery = waiting::task::for_signal("next preflight status update", source.next()).await.unwrap();
        let Delivery::Value(bytes, _) = delivery else { panic!("unexpected delivery") };
        last = decode_report(&bytes);
    }
    last.phase
}

#[tokio::test]
async fn unsupported_agents_and_unknown_cli_sources_are_refused_before_admission() {
    let dir = tempfile::tempdir().unwrap();
    let jobs = jobs(dir.path(), AgentClis::new(None, None, None, None));
    let job = Job::from_id([1; 16]);
    assert!(matches!(
        jobs.start_models(job, request(AgentKind::Unknown)).unwrap(),
        ModelDiscoverySubmission::Unsupported
    ));
    assert!(matches!(
        jobs.start_models(job, ModelDiscoveryRequest { cli_source: CliSource::Unknown, ..request(AgentKind::Codex) })
            .unwrap(),
        ModelDiscoverySubmission::Unsupported
    ));
    assert!(matches!(jobs.status_feed(&job.run()).unwrap(), Admission::Refused(Refusal::UnknownOrExpired)));
}

#[cfg(unix)]
#[tokio::test]
async fn codex_preflight_runs_to_completion_and_joins_duplicate_starts() {
    let dir = tempfile::tempdir().unwrap();
    let clis = fake_codex(
        dir.path(),
        r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*)
      printf '{"id":2,"result":{"account":{"type":"chatgpt","email":"dev@example.com","planType":"plus"},"requiresOpenaiAuth":true}}\n' ;;
    *'"method":"model/list"'*)
      printf '{"id":3,"result":{"data":[{"model":"gpt-5","displayName":"GPT-5","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high","isDefault":true,"hidden":false}],"nextCursor":null}}\n' ;;
  esac
done"#,
    );
    let jobs = jobs(dir.path(), clis);
    let first = Job::from_id([2; 16]);
    let ModelDiscoverySubmission::Started(started) = jobs.start_models(first, request(AgentKind::Codex)).unwrap()
    else {
        panic!("expected Started");
    };
    assert_eq!(started.run(), first.run());
    assert!(matches!(jobs.start_models(first, request(AgentKind::Codex)).unwrap(), ModelDiscoverySubmission::IdInUse));
    let phase = finish_phase(jobs.status_feed(&first.run()).unwrap()).await;
    let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
        panic!("expected catalog, got {phase:?}");
    };
    assert_eq!(cli_version, None, "explicit fake script override is not a pinned managed release");
    assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("dev@example.com"));
    assert_eq!(catalog.default_model, Some(ModelName::named("gpt-5")));
    assert_eq!(catalog.offered.len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_a_running_preflight_stops_the_cli_and_reaches_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let clis = fake_codex(dir.path(), &agents::testing::wait_for_cancellation(&pid_file));
    let jobs = jobs(dir.path(), clis);
    let job = Job::from_id([3; 16]);
    let ModelDiscoverySubmission::Started(started) = jobs.start_models(job, request(AgentKind::Codex)).unwrap() else {
        panic!("expected Started");
    };
    let fresh = Job::from_id([4; 16]);
    let ModelDiscoverySubmission::Existing(joined) = jobs.start_models(fresh, request(AgentKind::Codex)).unwrap()
    else {
        panic!("expected Existing");
    };
    assert_eq!(joined.run(), started.run());

    let pid = super::super::tests::recorded_pid(&pid_file).await;
    assert!(process::group_running(pid), "fake codex process group should be running before cancel");

    let feed = jobs.status_feed(&job.run()).unwrap();
    assert_eq!(jobs.cancel(&job.run()).unwrap(), Cancellation::Requested);
    let phase = finish_phase(feed).await;
    assert_eq!(phase, Phase::Cancelled);
    assert!(!process::group_running(pid), "CLI process group must have exited before Cancelled is confirmed");
}

#[cfg(unix)]
#[tokio::test]
async fn preflights_under_different_logins_run_apart_and_stopping_ends_both_and_refuses_more() {
    let dir = tempfile::tempdir().unwrap();
    let jobs = jobs(dir.path(), fake_codex(dir.path(), "exec sleep 60"));
    let start = |id: u8, login: &str| {
        let login = Some(AgentLogin { token: LoginToken::new(login) });
        let asked = ModelDiscoveryRequest { login, ..request(AgentKind::Codex) };
        jobs.start_models(Job::from_id([id; 16]), asked).unwrap()
    };

    assert!(matches!(start(6, "token-a"), ModelDiscoverySubmission::Started(_)));
    assert!(matches!(start(7, "token-b"), ModelDiscoverySubmission::Started(_)));
    jobs.stop_all().await;

    for id in [6, 7] {
        let ended = finish_phase(jobs.status_feed(&Job::<ModelDiscovery>::from_id([id; 16]).run()).unwrap()).await;
        assert_eq!(ended, Phase::Cancelled);
    }
    assert!(matches!(start(5, "token-a"), ModelDiscoverySubmission::Stopping));
}

#[cfg(unix)]
#[tokio::test]
async fn signed_out_ambient_preflights_settle_as_not_logged_in_for_every_agent() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, body: &str| program(dir.path(), name, body);
    let claude = write("claude-out", r#"printf '{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}\n'"#);
    let codex = write(
        "codex-out",
        r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*) printf '{"id":2,"result":{"account":null,"requiresOpenaiAuth":true}}\n' ;;
  esac
done"#,
    );
    let agy = write("agy-out", r#"printf "Error: not signed in; run 'agy login'\n" >&2; exit 1"#);
    let jobs = jobs(dir.path(), AgentClis::new(None, Some(claude), Some(codex), Some(agy)));

    for (idx, agent) in [AgentKind::Claude, AgentKind::Codex, AgentKind::Antigravity].into_iter().enumerate() {
        let job = Job::from_id([20 + u8::try_from(idx).unwrap(); 16]);
        let ModelDiscoverySubmission::Started(_) = jobs.start_models(job, request(agent)).unwrap() else {
            panic!("expected Started for {agent:?}");
        };
        let phase = finish_phase(jobs.status_feed(&job.run()).unwrap()).await;
        assert_eq!(phase, Phase::Finished(ModelDiscoveryOutcome::NotLoggedIn { cli_version: None }), "{agent:?}");
    }
}
