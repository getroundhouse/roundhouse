use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agents_managed::AgentClis;
use protocol::model::{AgentKind, AgentLogin, CliSource, LoginToken, ModelName};
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::{Admission, Delivery, Response};
use rrpc_jobs::{Cancellation, Job, Phase, Refusal, Report, Status};
use tokio::time::timeout;

use super::preflight::PreflightJobs;

const WITHIN: Duration = Duration::from_secs(10);

#[cfg(unix)]
fn fake_codex(dir: &Path, body: &str) -> AgentClis {
    use std::os::unix::fs::PermissionsExt as _;

    let script = dir.join("fake-codex");
    std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    AgentClis::new(None, None, Some(script), None)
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
        let delivery = timeout(WITHIN, source()).await.unwrap().unwrap();
        let Delivery::Value(bytes, _) = delivery else { panic!("unexpected delivery") };
        last = decode_report(&bytes);
    }
    last.phase
}

#[tokio::test]
async fn unsupported_agents_and_unknown_cli_sources_are_refused_before_admission() {
    let dir = tempfile::tempdir().unwrap();
    let jobs = Arc::new(PreflightJobs::for_test(
        AgentClis::new(None, None, None, None),
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));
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
    let jobs = Arc::new(PreflightJobs::for_test(
        clis,
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));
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
async fn antigravity_preflight_runs_to_completion_over_acp() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake-agy");
    let body = r#"#!/bin/sh
if [ "$1" = "login" ]; then
  printf 'Signed in as dev@example.com (Google OAuth).\n'
  exit 0
fi
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.6.1"}}}\n' ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-v7","models":{"availableModels":[{"modelId":"gemini-4-neon-high","name":"Gemini Neon (High)"}]},"configOptions":[{"id":"model","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"}]},{"id":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]}}\n' ;;
    *'"method":"session/close"'*)
      printf '{"jsonrpc":"2.0","id":3,"result":{}}\n' ;;
  esac
done
"#;
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let clis = AgentClis::new(None, None, None, Some(script));
    let jobs = Arc::new(PreflightJobs::for_test(
        clis,
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));
    let job = Job::from_id([10; 16]);
    let ModelDiscoverySubmission::Started(_) = jobs.start_models(job, request(AgentKind::Antigravity)).unwrap() else {
        panic!("expected Started");
    };
    let phase = finish_phase(jobs.status_feed(&job.run()).unwrap()).await;
    let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
        panic!("expected catalog, got {phase:?}");
    };
    assert_eq!(cli_version, None, "explicit fake script override is not a pinned managed release");
    assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("dev@example.com"));
    assert_eq!(catalog.default_model, Some(ModelName::named("gemini-4-neon")));
    assert_eq!(catalog.offered.len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn claude_preflight_runs_to_completion_over_stream_json() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake-claude");
    let body = r#"#!/bin/sh
if [ "$1" = "auth" ]; then
  printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"ada@example.com","orgId":"0000","subscriptionType":"max"}\n'
  exit 0
fi
while IFS= read -r line; do
  case "$line" in
    *'"subtype":"initialize"'*)
      printf '{"type":"control_response","response":{"subtype":"success","request_id":"roundhouse-login-initialize","response":{"account":{"apiProvider":"firstParty"},"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"claude-opus-4-6","resolvedModel":"claude-opus-4-6","displayName":"Opus 4.6","overflow":true,"supportedEffortLevels":["low","medium","high","max"]}]}}}\n' ;;
  esac
done
"#;
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let clis = AgentClis::new(None, Some(script), None, None);
    let jobs = Arc::new(PreflightJobs::for_test(
        clis,
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));
    let job = Job::from_id([12; 16]);
    let ModelDiscoverySubmission::Started(_) = jobs.start_models(job, request(AgentKind::Claude)).unwrap() else {
        panic!("expected Started");
    };
    let phase = finish_phase(jobs.status_feed(&job.run()).unwrap()).await;
    let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
        panic!("expected catalog, got {phase:?}");
    };
    assert_eq!(cli_version, None);
    assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("ada@example.com"));
    assert_eq!(catalog.default_model, Some(ModelName::named("opus")));
    assert_eq!(catalog.offered.len(), 1);
    assert_eq!(catalog.offered[0].label, "Opus 5.5");
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_a_running_preflight_stops_the_cli_and_reaches_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let body = format!("printf '%s\\n' \"$$\" > '{}'\nexec sleep 60", pid_file.display());
    let clis = fake_codex(dir.path(), &body);
    let jobs = Arc::new(PreflightJobs::for_test(
        clis,
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));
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

    waiting::task::until(WITHIN, "fake codex to record its pid", || {
        std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<u32>().ok()).is_some()
    })
    .await;
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(process::group_running(pid), "fake codex process group should be running before cancel");

    let feed = jobs.status_feed(&job.run()).unwrap();
    assert_eq!(jobs.cancel(&job.run()).unwrap(), Cancellation::Requested);
    let phase = finish_phase(feed).await;
    assert_eq!(phase, Phase::Cancelled);
    assert!(!process::group_running(pid), "CLI process group must have exited before Cancelled is confirmed");

    // Different logins must not coalesce onto the same discovery job.
    let first_login = Job::from_id([6; 16]);
    let second_login = Job::from_id([7; 16]);
    let req_a = ModelDiscoveryRequest {
        login: Some(AgentLogin { token: LoginToken::new("token-a") }),
        ..request(AgentKind::Codex)
    };
    let req_b = ModelDiscoveryRequest {
        login: Some(AgentLogin { token: LoginToken::new("token-b") }),
        ..request(AgentKind::Codex)
    };
    assert!(matches!(jobs.start_models(first_login, req_a).unwrap(), ModelDiscoverySubmission::Started(_)));
    assert!(matches!(jobs.start_models(second_login, req_b).unwrap(), ModelDiscoverySubmission::Started(_)));
    jobs.stop_all().await;
    assert!(matches!(
        jobs.start_models(Job::from_id([5; 16]), request(AgentKind::Codex)).unwrap(),
        ModelDiscoverySubmission::Stopping
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn signed_out_ambient_preflights_settle_as_not_logged_in_for_every_agent() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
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
    let jobs = Arc::new(PreflightJobs::for_test(
        AgentClis::new(None, Some(claude), Some(codex), Some(agy)),
        dir.path().join("scratch"),
        dir.path().join("state"),
        crate::testing::given(),
    ));

    for (idx, agent) in [AgentKind::Claude, AgentKind::Codex, AgentKind::Antigravity].into_iter().enumerate() {
        let job = Job::from_id([20 + u8::try_from(idx).unwrap(); 16]);
        let ModelDiscoverySubmission::Started(_) = jobs.start_models(job, request(agent)).unwrap() else {
            panic!("expected Started for {agent:?}");
        };
        let phase = finish_phase(jobs.status_feed(&job.run()).unwrap()).await;
        assert_eq!(phase, Phase::Finished(ModelDiscoveryOutcome::NotLoggedIn { cli_version: None }), "{agent:?}");
    }
}
