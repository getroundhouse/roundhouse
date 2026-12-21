//! Exercise Worker 7 `Preflight` + `Jobs` RPCs (start, deduplication, status watch, cancellation) over a real Iroh
//! link.

#![cfg(test)]

use std::path::Path;

use protocol::model::{AgentKind, CliSource, InstanceId, ModelName, ProviderName};
use protocol::worker::connection::StopOutcome;
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::Admission;
use rrpc_jobs::{Cancellation, Job, Phase, StatusWatch};
use test_hub::TestHub;

use crate::worker_seven::{BUILD, WITHIN, accept, listen, start_with_env, ticket, within};

fn machine_with_fake_codex(dir: &Path, body: &str) -> process::Environment {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = bin.join("codex");
    process::testing::write_program(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut env = process::testing::WholeEnvironment::for_a_test(&dir.join("home"));
    env.put_first_on_path(&bin);
    env.given()
}

fn discovery_request() -> ModelDiscoveryRequest {
    ModelDiscoveryRequest { agent: AgentKind::Codex, cli_source: CliSource::System, login: None, timeout_ms: 10_000 }
}

async fn wait_phase(mut watch: StatusWatch<ModelDiscovery>) -> Phase<ModelDiscoveryProgress, ModelDiscoveryOutcome> {
    let mut phase = watch.initial.phase.clone();
    while phase.active() {
        phase = watch.next().await.unwrap().phase;
    }
    phase
}

#[test]
fn worker_seven_runs_model_discovery_job_and_deduplicates_over_iroh() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-ok");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let machine = machine_with_fake_codex(
        dir.path(),
        r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*)
      printf '{"id":2,"result":{"account":{"type":"chatgpt","email":"dev@example.com","planType":"plus"},"requiresOpenaiAuth":true}}\n' ;;
    *'"method":"model/list"'*)
      printf '{"id":3,"result":{"data":[{"model":"gpt-5.4","displayName":"GPT-5.4","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high","isDefault":true,"hidden":false}],"nextCursor":null}}\n' ;;
  esac
done"#,
    );
    within(async {
        let listener = listen(dir.path()).await;
        let worker = start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, machine).await;
        let link = accept(hub, &listener).await.unwrap();

        let job = Job::from_id([7; 16]);
        let ModelDiscoverySubmission::Started(accepted) = link.start_models(job, discovery_request()).await.unwrap()
        else {
            panic!("expected Started");
        };
        assert_eq!(accepted.run(), job.run());
        assert!(matches!(
            link.start_models(job, discovery_request()).await.unwrap(),
            ModelDiscoverySubmission::IdInUse
        ));
        let Admission::Accepted(watch) = link.watch_models_job(accepted).await.unwrap() else {
            panic!("expected accepted status watch");
        };
        let phase = wait_phase(watch).await;
        let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
            panic!("expected Found outcome, got {phase:?}");
        };
        assert_eq!(cli_version, None, "system CLI does not report a managed release version");
        assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("dev@example.com"));
        assert_eq!(catalog.default_model, Some(ModelName::named("gpt-5.4")));
        assert_eq!(catalog.offered.len(), 1);

        assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}

#[cfg(unix)]
#[test]
fn cancelling_a_worker_seven_preflight_job_stops_the_cli_and_reaches_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("codex.pid");
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-cancel");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let machine = machine_with_fake_codex(
        dir.path(),
        &format!("printf '%s\\n' \"$$\" > '{}'\nexec sleep 60", pid_file.display()),
    );

    within(async {
        let listener = listen(dir.path()).await;
        let worker = start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, machine).await;
        let link = accept(hub, &listener).await.unwrap();

        let job = Job::from_id([8; 16]);
        let ModelDiscoverySubmission::Started(accepted) = link.start_models(job, discovery_request()).await.unwrap()
        else {
            panic!("expected Started");
        };
        let joined = link.start_models(Job::from_id([9; 16]), discovery_request()).await.unwrap();
        assert!(matches!(joined, ModelDiscoverySubmission::Existing(existing) if existing.run() == accepted.run()));
        waiting::task::until(WITHIN, "fake codex to record its pid", || {
            std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<u32>().ok()).is_some()
        })
        .await;
        let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        assert!(process::group_running(pid), "fake codex should be running before cancel");

        let Admission::Accepted(watch) = link.watch_models_job(accepted).await.unwrap() else {
            panic!("expected accepted status watch");
        };
        assert_eq!(link.cancel_job(accepted.run()).await.unwrap(), Cancellation::Requested);
        assert_eq!(wait_phase(watch).await, Phase::Cancelled);
        assert!(!process::group_running(pid), "CLI process group must have exited before Cancelled is confirmed");

        assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}

#[test]
fn retiring_an_ephemeral_worker_drops_its_generation_and_rejects_late_arrival() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-retire");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();

    within(async {
        let listener = listen(dir.path()).await;
        let worker =
            start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, process::Environment::NONE)
                .await;
        let link = accept(hub, &listener).await.unwrap();
        assert!(hub.worker_v7_tracked(&instance));

        // Retire before the accepted link reaches `accept_worker_v7`, simulating a late arrival during teardown.
        hub.store().instance_destroying(&instance).unwrap();
        hub.retire_worker_v7(&instance);
        assert!(!hub.worker_v7_tracked(&instance), "retirement must clear generation table");
        let _ = link.closed().await;

        hub.accept_worker_v7(link);
        assert!(!hub.worker_v7_tracked(&instance), "late arrival after retirement must not strand a waiting link");

        worker.task.abort();
        listener.close().await;
    });
}

#[cfg(unix)]
fn machine_with_fake_program(dir: &Path, name: &str, body: &str) -> process::Environment {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    process::testing::write_program(&bin.join(name), format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut env = process::testing::WholeEnvironment::for_a_test(&dir.join("home"));
    env.put_first_on_path(&bin);
    env.given()
}

#[cfg(unix)]
#[test]
fn worker_seven_discovers_antigravity_models_over_iroh() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-agy");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let machine = machine_with_fake_program(
        dir.path(),
        "agy",
        r#"if [ "$1" = "login" ]; then
  printf 'Signed in as dev@example.com (Google OAuth).\n'
  exit 0
fi
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.6.1"}}}\n' ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-agy","models":{"availableModels":[{"modelId":"gemini-4-neon-high","name":"Gemini Neon (High)"},{"modelId":"gemini-pro-orchestrator","name":"Orchestrator"}]},"configOptions":[{"id":"model","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini Neon"},{"value":"gemini-pro-orchestrator","name":"Orchestrator"}]},{"id":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]}}\n' ;;
    *'"value":"gemini-pro-orchestrator"'*)
      printf '{"jsonrpc":"2.0","id":3,"result":{"configOptions":[{"id":"model","currentValue":"gemini-pro-orchestrator","options":[]}]}}\n' ;;
    *'"method":"session/close"'*)
      printf '{"jsonrpc":"2.0","id":4,"result":{}}\n' ;;
  esac
done"#,
    );

    within(async {
        let listener = listen(dir.path()).await;
        let worker = start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, machine).await;
        let link = accept(hub, &listener).await.unwrap();

        let job = Job::from_id([11; 16]);
        let req = ModelDiscoveryRequest {
            agent: AgentKind::Antigravity,
            cli_source: CliSource::System,
            login: None,
            timeout_ms: 10_000,
        };
        let ModelDiscoverySubmission::Started(accepted) = link.start_models(job, req).await.unwrap() else {
            panic!("expected Started");
        };
        let Admission::Accepted(watch) = link.watch_models_job(accepted).await.unwrap() else {
            panic!("expected accepted status watch");
        };
        let phase = wait_phase(watch).await;
        let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
            panic!("expected Found outcome, got {phase:?}");
        };
        assert_eq!(cli_version, None);
        assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("dev@example.com"));
        assert_eq!(catalog.default_model, Some(ModelName::named("gemini-4-neon")));
        assert_eq!(catalog.offered.len(), 2);
        assert!(catalog.offered[1].efforts.is_empty(), "orchestrator exposes no effort levels");

        assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}

#[cfg(unix)]
#[test]
fn worker_seven_discovers_claude_models_over_iroh() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-claude");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    process::testing::write_program(
        &bin.join("claude"),
        r#"#!/bin/sh
if [ "$1" = "auth" ]; then
  printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"ada@example.com","orgId":"0000","subscriptionType":"max"}\n'
  exit 0
fi
while IFS= read -r line; do
  case "$line" in
    *'"subtype":"initialize"'*)
      printf '{"type":"control_response","response":{"subtype":"success","request_id":"roundhouse-login-initialize","response":{"account":{"apiProvider":"firstParty"},"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"claude-opus-4-6","resolvedModel":"claude-opus-4-6","displayName":"Opus 4.6","overflow":true,"supportedEffortLevels":["low","medium","high","max"]},{"value":"us.anthropic.claude-opus-4-1-20250805-v1:0","resolvedModel":"us.anthropic.claude-opus-4-1-20250805-v1:0","displayName":"Opus 4.1"}]}}}\n' ;;
  esac
done
"#,
    )
    .unwrap();
    let mut env = process::testing::WholeEnvironment::for_a_test(&dir.path().join("home"));
    env.put_first_on_path(&bin);
    let machine = env.given();

    within(async {
        let listener = listen(dir.path()).await;
        let worker = start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, machine).await;
        let link = accept(hub, &listener).await.unwrap();

        let job = Job::from_id([12; 16]);
        let req = ModelDiscoveryRequest {
            agent: AgentKind::Claude,
            cli_source: CliSource::System,
            login: None,
            timeout_ms: 10_000,
        };
        let ModelDiscoverySubmission::Started(accepted) = link.start_models(job, req).await.unwrap() else {
            panic!("expected Started");
        };
        let Admission::Accepted(watch) = link.watch_models_job(accepted).await.unwrap() else {
            panic!("expected accepted status watch");
        };
        let phase = wait_phase(watch).await;
        let Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) = phase else {
            panic!("expected Found outcome, got {phase:?}");
        };
        assert_eq!(cli_version, None);
        assert_eq!(account.as_ref().and_then(|a| a.email.as_deref()), Some("ada@example.com"));
        assert_eq!(catalog.default_model, Some(ModelName::named("opus")));
        assert_eq!(catalog.offered.len(), 2);
        assert_eq!(catalog.offered[0].label, "Opus 5.5");
        assert!(catalog.offered[1].efforts.is_empty(), "Opus 4.1 exposes no effort levels");

        assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}

#[cfg(unix)]
#[test]
fn worker_seven_reports_not_logged_in_over_iroh() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v7-signed-out");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let machine = machine_with_fake_codex(
        dir.path(),
        r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*) printf '{"id":2,"result":{"account":null,"requiresOpenaiAuth":true}}\n' ;;
  esac
done"#,
    );

    within(async {
        let listener = listen(dir.path()).await;
        let worker = start_with_env(ticket(hub, &listener, &instance).await, dir.path(), BUILD, machine).await;
        let link = accept(hub, &listener).await.unwrap();

        let job = Job::from_id([13; 16]);
        let ModelDiscoverySubmission::Started(accepted) = link.start_models(job, discovery_request()).await.unwrap()
        else {
            panic!("expected Started");
        };
        let Admission::Accepted(watch) = link.watch_models_job(accepted).await.unwrap() else {
            panic!("expected accepted status watch");
        };
        assert_eq!(wait_phase(watch).await, Phase::Finished(ModelDiscoveryOutcome::NotLoggedIn { cli_version: None }));

        assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}
