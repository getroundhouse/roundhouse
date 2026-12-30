//! Cancelling a Worker 8 preflight over a real Iroh link. `model_discovery` runs one to its end.

#![cfg(test)]

use std::path::Path;

use protocol::model::{AgentKind, CliSource, InstanceId, ProviderName};
use protocol::worker::connection::StopOutcome;
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::Admission;
use rrpc_jobs::{Cancellation, Job, Phase, StatusWatch};
use test_hub::TestHub;

use crate::worker_eight::{BUILD, WITHIN, accept, listen, start_with_env, ticket, within};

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
fn cancelling_a_worker_eight_preflight_job_stops_the_cli_and_reaches_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("codex.pid");
    let test = TestHub::new();
    let instance = InstanceId::from("preflight-v8-cancel");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    let machine = machine_with_fake_codex(dir.path(), &agents::testing::wait_for_cancellation(&pid_file));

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
