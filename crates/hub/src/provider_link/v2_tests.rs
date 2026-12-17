use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use protocol::Build;
use protocol::client::ErrorCode;
use protocol::model::{ProviderDeclaration, ProviderStatus};
use protocol::provider::inventory::{Instances, Inventory};
use protocol::provider::machines::{Binding, Declaration, GithubCredentials, Machines, OPEN_TIMEOUT, OpenOutcome};
use protocol::provider::v2::{HubToProvider, ProviderV2};
use providers::{
    ClonePersistence, Feature, Provider, ProviderError, WorkerEnvironment, WorkerFilesystem, WorkerMachines,
};
use rrpc::{Context, Error, HandlerResult, Side};
use rrpc_runtime::{Connection, Limits};
use tokio::io::{AsyncReadExt, DuplexStream, split};
use tokio::time::{Instant, timeout};

use super::opening::{Opened, Protocol, in_memory};
use super::tests::{linked, open_once};
use super::{Open, PROGRAM_GRACE};
use crate::child_process::{ChildProcess, Stderr, spawn_in};
use crate::provider_set::tests::{RECORDING, recording_args};

const WITHIN: Duration = Duration::from_secs(10);

pub(super) fn recording(dir: &Path, pending: DuplexStream) -> Open {
    let args = recording_args(dir);
    let environment = process::testing::WholeEnvironment::for_a_test(dir).given();
    let first = parking_lot::Mutex::new(Some(pending));
    Open::new(Protocol::Two, move |_| {
        let mut args = args.clone();
        let pending = first.lock().take();
        if pending.is_none() {
            args.extend(["--separate".into(), "--ephemeral".into(), "--per-workspace".into()]);
        }
        let given = environment.clone();
        Box::pin(async move {
            let mut child = spawn_in(RECORDING, &args, &given, Stderr::Hubs)?;
            if let Some(pending) = pending {
                // Model a descendant holding stdout open. Only process exit can retire this declaration.
                child.reader = Box::new(child.reader.chain(pending));
            }
            Ok(Opened { reader: child.reader, writer: child.writer, process: Some(child.process) })
        })
    })
}

#[tokio::test]
async fn a_new_child_replaces_the_declaration_and_worker_build_comes_from_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let (held_open, pending) = tokio::io::duplex(1);
    let mut provider = linked("on-demand", WITHIN, recording(dir.path(), pending));
    provider.build = Build::from_stamp(Some("hub-release"), Some("9"));
    let mut state = provider.state();

    assert_eq!(provider.environment().await.unwrap(), WorkerEnvironment::HUB_MACHINE);
    let binding = std::fs::read_to_string(dir.path().join("made.binding")).unwrap();
    let (pid, scope) = binding.split_once(' ').unwrap();
    assert_eq!(scope, "h hub-release");
    assert!(provider.capabilities().has(Feature::ProjectGithub));
    assert!(matches!(provider.worker_state(&"i".into()).await, Err(ProviderError::Unsupported(_))));
    assert_eq!(state.borrow().status, ProviderStatus::Connected);

    let previous = provider.connection().await.unwrap();
    process::signal_group(pid.parse().unwrap(), process::Signal::Kill);
    timeout(WITHIN, state.wait_for(|s| s.status == ProviderStatus::Disconnected))
        .await
        .expect("child exit must disconnect the provider even while stdout stays open")
        .unwrap();
    assert!(state.borrow().declared.is_none());
    assert!(provider.capabilities().features.is_empty());

    let second = provider.environment().await.unwrap();
    drop(held_open);
    previous.end(PROGRAM_GRACE).await;
    assert_eq!(second.filesystem, WorkerFilesystem::Separate);
    assert_eq!(second.clones, ClonePersistence::Ephemeral);
    assert_eq!(second.machines, WorkerMachines::PerWorkspace);
    assert_eq!(state.borrow().declared.as_ref().unwrap().environment, second);
    provider.shut_down(PROGRAM_GRACE).await;
    assert!(state.borrow().declared.is_none());
    assert!(provider.environment().await.is_err());
}

struct BadDeclaration;

impl Machines for BadDeclaration {
    fn open(&self, cx: Context, _: Binding) -> impl Future<Output = HandlerResult<OpenOutcome>> {
        let environment = WorkerEnvironment { machines: WorkerMachines::Unknown, ..WorkerEnvironment::HUB_MACHINE };
        let declared = ProviderDeclaration {
            capabilities: providers::Capabilities { features: vec![Feature::ProjectGithub], targets: vec![] },
            info: None,
            environment,
        };
        let reply = Declaration::new("elsewhere".into(), "test".into(), declared);
        std::future::ready(cx.reply(OpenOutcome::Opened(reply)))
    }
}

async fn responder<P: rrpc::Profile>(stream: DuplexStream) -> rrpc::Result<rrpc_stdio::Stdio> {
    let (reader, writer) = split(stream);
    rrpc_stdio::negotiate_profile::<P>(reader, writer, Side::Responder, b"parent".to_vec(), Limits::default()).await
}

#[tokio::test]
async fn a_wrong_profile_or_invalid_placement_never_publishes_a_declaration_or_tries_json() {
    let opens = Arc::new(AtomicUsize::new(0));
    let open = in_memory(Protocol::Two, opens.clone(), |attempt, stream| async move {
        if attempt == 0 {
            let result = responder::<protocol::client::v7::ClientV7>(stream).await;
            assert!(matches!(result, Err(Error::Incompatible)));
        } else {
            let pipes = responder::<ProviderV2>(stream).await.unwrap();
            let rpc =
                Connection::<ProviderV2>::builder(pipes).serve(HubToProvider::server(BadDeclaration)).start().unwrap();
            rpc.closed().await;
        }
    });
    let provider = linked("elsewhere", WITHIN, open);
    for expected in [Error::Incompatible, Error::Malformed] {
        let Err(ProviderError::Io { source, .. }) = provider.environment().await else { panic!() };
        assert_eq!(source.get_ref().unwrap().downcast_ref::<Error>(), Some(&expected));
        let state = provider.state();
        assert_eq!(state.borrow().status, ProviderStatus::Failed);
        assert!(state.borrow().declared.is_none());
        assert!(!provider.capabilities().has(Feature::ProjectGithub));
        assert_eq!(provider.github_credentials(), None);
    }
    assert_eq!(opens.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn confirming_the_profile_and_reading_the_declaration_share_one_budget() {
    let open = in_memory(Protocol::Two, Arc::default(), |_, stream| async move {
        tokio::time::advance(OPEN_TIMEOUT / 2).await;
        let _pipes = responder::<ProviderV2>(stream).await.unwrap();
        std::future::pending::<()>().await;
    });
    let provider = linked("slow", WITHIN, open);
    let started = Instant::now();

    let Err(ProviderError::Io { source, .. }) = provider.environment().await else { panic!() };
    assert_eq!(source.kind(), std::io::ErrorKind::TimedOut);
    assert_eq!(started.elapsed(), OPEN_TIMEOUT);
    assert!(provider.state().borrow().declared.is_none());
}

#[tokio::test]
async fn a_provider_that_cannot_bind_answers_once_without_exposing_a_declaration() {
    let opens = Arc::new(AtomicUsize::new(0));
    let open = in_memory(Protocol::Two, opens.clone(), |_, stream| async move {
        let (reader, writer) = split(stream);
        providers::serve::serve_v2(
            |_| Err(ProviderError::Unsupported("serve this hub")),
            "provider-build",
            reader,
            writer,
        )
        .await
        .unwrap();
    });
    let provider = linked("unavailable", WITHIN, open);
    let Err(ProviderError::Answered(error)) = provider.environment().await else { panic!() };
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    let state = provider.state();
    assert_eq!(state.borrow().status, ProviderStatus::Failed);
    assert!(state.borrow().declared.is_none());
}

impl Instances for BadDeclaration {
    fn inventory(&self, _: Context) -> impl Future<Output = rrpc::Result<rrpc::Feed<Inventory, Inventory>>> {
        std::future::ready(Err(Error::Unauthorized))
    }
}

#[tokio::test(start_paused = true)]
async fn losing_the_transport_ends_a_stubborn_child_and_shutdown_joins_that_cleanup() {
    for (close_rpc, shutdown) in [(false, false), (false, true), (true, false)] {
        let dir = tempfile::tempdir().unwrap();
        let local = super::tests::local(dir.path());
        let (hub, server) = tokio::io::duplex(4096);
        let (reader, writer) = split(server);
        let serving = tokio::spawn(providers::serve::serve_v2(move |_| Ok(local.clone()), "build", reader, writer));
        let (reader, writer) = split(hub);
        let process = ChildProcess::until_killed();
        let exited = process.exited();
        let pipes = Opened { reader: Box::new(reader), writer: Box::new(writer), process: Some(process) };
        let open = open_once(Protocol::Two, pipes);
        let provider = linked("stubborn", WITHIN, open);
        let mut state = provider.state();
        let connection = provider.connection().await.unwrap();
        assert_eq!(provider.github_credentials(), Some(GithubCredentials::Machine));
        if close_rpc {
            connection.rpc().unwrap().close(Error::Disconnected);
            assert_eq!(state.borrow().status, ProviderStatus::Connected);
            assert_eq!(provider.github_credentials(), None);
        }
        serving.abort();

        timeout(WITHIN, state.wait_for(|s| s.status == ProviderStatus::Disconnected)).await.unwrap().unwrap();
        assert!(state.borrow().declared.is_none());
        let lost = Instant::now();
        if shutdown {
            // Cancelling one waiter must leave cleanup running for the next.
            assert!(timeout(PROGRAM_GRACE / 2, connection.end(PROGRAM_GRACE)).await.is_err());
            timeout(WITHIN, provider.shut_down(PROGRAM_GRACE)).await.unwrap();
            assert_eq!(lost.elapsed(), PROGRAM_GRACE);
        }
        timeout(WITHIN, exited).await.unwrap();
        assert_eq!(lost.elapsed(), PROGRAM_GRACE);
    }
}
