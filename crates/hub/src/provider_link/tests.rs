use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::client::{ApiError, ErrorCode};
use protocol::provider::{ANSWERED_WITHIN, PROVIDER_PROTOCOL_VERSION};
use providers::local::{LocalConfig, LocalProvider};
use providers::{Feature, WorkerBuilds};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

use super::*;
use crate::Timers;
use crate::machine_environment::MachineEnvironment;
use crate::published_workers::PublishedWorkers;

const HELLO_WITHIN: Duration = Timers::DEFAULT.provider_hello_within;

pub(super) fn opening<F, Fut>(opens: Arc<AtomicUsize>, serves: F) -> Open
where
    F: Fn(usize, DuplexStream) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    Box::new(move || {
        let (hub_end, provider_end) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serves(opens.fetch_add(1, Ordering::SeqCst), provider_end));
        let (reader, writer) = tokio::io::split(hub_end);
        let opened = Opened { reader: Box::new(reader), writer: Box::new(writer), process: None };
        Box::pin(async move { io::Result::Ok(opened) })
    })
}

fn local(dir: &Path) -> Arc<dyn Provider> {
    Arc::new(LocalProvider::new(LocalConfig {
        worker_exe: dir.join("roundhoused"),
        instances_dir: dir.join("instances"),
        workspaces_root: dir.join("workspaces"),
        clones_dir: dir.join("clones"),
        worker_logs_dir: dir.join("worker-logs"),
        environment: process::Environment::NONE,
        dials: false,
        hub_address_file: None,
    }))
}

fn serving_local(dir: &Path) -> Open {
    let made = local(dir);
    opening(Arc::default(), move |_, stdio| {
        let made = made.clone();
        async move {
            let (reader, writer) = tokio::io::split(stdio);
            let _ = providers::serve::serve(Box::new(move |_| Ok(made)), "test", reader, writer).await;
        }
    })
}

/// Exits on reading a request it has `None` for. Once the answers are used up it stays, as a provider does until its
/// stdin closes.
pub(super) async fn scripted(
    stdio: DuplexStream,
    answers: Vec<Option<ProviderOutcome>>,
    asked: Arc<Mutex<Vec<Value>>>,
) {
    let (reader, mut writer) = tokio::io::split(stdio);
    let mut lines = BufReader::new(reader).lines();
    for answer in answers {
        let Ok(Some(line)) = lines.next_line().await else { return };
        let call: Value = serde_json::from_str(&line).unwrap();
        asked.lock().push(call["request"].clone());
        let Some(outcome) = answer else { return };
        let reply = ProviderFrame::Reply { id: call["id"].as_u64().unwrap(), outcome };
        writer.write_all(&frame::encode(&reply).unwrap()).await.unwrap();
    }
    while let Ok(Some(_)) = lines.next_line().await {}
}

fn hello() -> ProviderOutcome {
    hello_of_machines(Vec::new())
}

/// A provider whose machines are `targets`.
pub(super) fn hello_of_machines(targets: Vec<protocol::model::WorkerTarget>) -> ProviderOutcome {
    ProviderOutcome::Response(ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: PROVIDER_PROTOCOL_VERSION,
        provider: "scripted".into(),
        build: "test".into(),
        capabilities: Capabilities { targets, features: vec![Feature::Snapshots] },
        environment: providers::WorkerEnvironment::default(),
    }))
}

pub(super) fn ok() -> ProviderOutcome {
    ProviderOutcome::Response(ProviderResponse::Ok)
}

async fn started(open: Open) -> ProgramProvider {
    let provider = linked("elsewhere", HELLO_WITHIN, open);
    provider.say_hello().await.unwrap();
    provider
}

/// One whose hub reads nothing a release published.
pub(super) fn linked(name: &str, hello_within: Duration, open: Open) -> ProgramProvider {
    let published = Arc::new(PublishedWorkers::none());
    ProgramProvider::new(name.into(), "h".into(), Build::UNSTAMPED, hello_within, open, published)
}

/// One that has said nothing yet, whose machines are `targets`.
pub(crate) fn provider_making(name: &str, targets: Vec<protocol::model::WorkerTarget>) -> Arc<ProgramProvider> {
    let open = opening(Arc::default(), move |_, stdio| {
        scripted(stdio, vec![Some(hello_of_machines(targets.clone()))], Arc::default())
    });
    Arc::new(linked(name, HELLO_WITHIN, open))
}

pub(crate) fn provider_that_cant_start(name: &str) -> Arc<ProgramProvider> {
    let open: Open = Box::new(|| Box::pin(async { Err::<Opened, _>(io::Error::other("no such program")) }));
    Arc::new(linked(name, HELLO_WITHIN, open))
}

#[tokio::test]
async fn it_answers_what_its_programs_provider_answers() {
    let dir = tempfile::tempdir().unwrap();
    let provider = linked("elsewhere", HELLO_WITHIN, serving_local(dir.path()));
    let id = InstanceId::from("i");
    assert_eq!(provider.name(), "elsewhere");
    assert_eq!(
        provider.environment().await.unwrap(),
        providers::WorkerEnvironment::HUB_MACHINE,
        "says hello first and returns what the provider declared"
    );
    assert!(provider.capabilities().has(Feature::FilesystemSurvivesStop), "as the provider's hello said");

    provider.create(&id, None, None).await.unwrap();
    provider.start(&id, &WorkerBuilds::default(), Some(&a_ticket())).await.unwrap();
    let connected = provider.connect(&id).await;
    assert!(matches!(connected, Err(ProviderError::Unsupported(_))), "its workers dial the hub: {connected:?}");
    // No worker has claimed the instance, so the local provider can't say that none will.
    assert_eq!(provider.worker_state(&id).await.unwrap(), providers::WorkerLiveness::Unknown);
    let listed = provider.list().await.unwrap();
    assert_eq!(listed.iter().map(|i| i.instance_id.as_str()).collect::<Vec<_>>(), ["i"]);
    provider.end_worker(&id).await.unwrap();
    provider.destroy(&id).await.unwrap();

    let Err(ProviderError::Answered(e)) = provider.make_base_image(&id).await else { panic!("local makes none") };
    assert_eq!(e.code, ErrorCode::Unsupported, "the provider's code comes through: {e:?}");
}

#[tokio::test]
async fn the_provider_opens_preflight_for_a_launch_before_any_instance_exists() {
    let dir = tempfile::tempdir().unwrap();
    let provider = started(serving_local(dir.path())).await;
    let checkout = dir.path().to_str().unwrap();
    let command = provider
        .open_preflight(&providers::OpenPreflight {
            project: protocol::model::RepoOrigin::Checkout { path: checkout.into() },
            agent: protocol::model::AgentKind::Codex,
        })
        .await
        .unwrap();
    assert_eq!(command.args, ["preflight", "codex", "--", checkout]);
    assert!(provider.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_request_whose_provider_exits_before_answering_is_asked_again_of_a_new_one() {
    let opens = Arc::new(AtomicUsize::new(0));
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let heard = asked.clone();
    let open = opening(opens.clone(), move |n, stdio| {
        let answer = (n > 0).then(ok);
        scripted(stdio, vec![Some(hello()), answer], heard.clone())
    });
    let provider = started(open).await;

    provider.start(&"i".into(), &WorkerBuilds::default(), Some(&a_ticket())).await.unwrap();

    assert_eq!(opens.load(Ordering::SeqCst), 2);
    let asked = asked.lock();
    let starts: Vec<_> = asked.iter().filter(|request| request["method"] == "start").collect();
    assert_eq!(starts.len(), 2, "{asked:?}");
    assert_eq!(starts[0], starts[1], "the same request again");
}

#[tokio::test]
async fn it_gives_up_on_a_provider_that_exits_again() {
    let opens = Arc::new(AtomicUsize::new(0));
    let open = opening(opens.clone(), |_, stdio| scripted(stdio, vec![Some(hello()), None], Arc::default()));
    let provider = started(open).await;

    let Err(ProviderError::Io { source, .. }) = provider.end_worker(&"i".into()).await else {
        panic!("it can't answer")
    };
    assert_eq!(source.kind(), io::ErrorKind::BrokenPipe);
    assert_eq!(opens.load(Ordering::SeqCst), 2, "the first provider, and one it was asked again of");
}

/// It runs on tokio's paused clock. The limit isn't the product's, so a hello that went by another moves the clock
/// elsewhere.
#[tokio::test(start_paused = true)]
async fn a_provider_that_doesnt_say_hello_within_its_limit_isnt_used() {
    let open = opening(Arc::default(), |_, stdio| async move {
        let _held = stdio;
        std::future::pending::<()>().await;
    });
    let within = Duration::from_secs(3);
    let provider = linked("silent", within, open);
    let asked = tokio::time::Instant::now();

    let said = tokio::time::timeout(Duration::from_secs(60), provider.say_hello()).await.expect("no time limit");
    let Err(ProviderError::Io { source, .. }) = said else { panic!("it never answered") };

    assert_eq!(source.kind(), io::ErrorKind::TimedOut);
    assert_eq!(asked.elapsed(), within, "it gave up at another time than its limit");
}

#[tokio::test]
async fn a_hello_that_the_provider_refuses_fails_whatever_needed_it_as_io() {
    let refused = ProviderOutcome::Error(ApiError::new(ErrorCode::Conflict, "serving hub g"));
    let open = opening(Arc::default(), move |_, stdio| scripted(stdio, vec![Some(refused.clone())], Arc::default()));
    let provider = linked("taken", HELLO_WITHIN, open);

    let stopped = provider.end_worker(&"i".into()).await;

    let Err(ProviderError::Io { source, .. }) = &stopped else { panic!("{stopped:?}") };
    assert_eq!(source.to_string(), "serving hub g");
}

#[tokio::test]
async fn a_provider_that_chose_another_version_is_not_used() {
    let chose_another = ProviderOutcome::Response(ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: PROVIDER_PROTOCOL_VERSION + 1,
        provider: "scripted".into(),
        build: "test".into(),
        capabilities: Capabilities::default(),
        environment: providers::WorkerEnvironment::default(),
    }));
    let open =
        opening(Arc::default(), move |_, stdio| scripted(stdio, vec![Some(chose_another.clone())], Arc::default()));
    let provider = linked("elsewhere", HELLO_WITHIN, open);

    let said = provider.say_hello().await;

    assert!(matches!(&said, Err(ProviderError::Io { .. })), "{said:?}");
}

#[tokio::test]
async fn a_reply_of_another_kind_than_its_request_names_fails_it() {
    let answers = vec![Some(hello()), Some(ok()), Some(ok())];
    let open = opening(Arc::default(), move |_, stdio| scripted(stdio, answers.clone(), Arc::default()));
    let provider = started(open).await;
    let greeted = opening(Arc::default(), |_, stdio| scripted(stdio, vec![Some(ok())], Arc::default()));
    let greeted = linked("elsewhere", HELLO_WITHIN, greeted);

    let listed = provider.list().await;
    let stopped = provider.end_worker(&"i".into()).await;
    let said = greeted.say_hello().await;

    assert!(matches!(&listed, Err(ProviderError::Io { .. })), "{listed:?}");
    assert!(stopped.is_ok(), "{stopped:?}");
    assert!(matches!(&said, Err(ProviderError::Io { .. })), "{said:?}");
}

#[tokio::test(start_paused = true)]
async fn a_request_a_provider_never_answers_is_given_up_on() {
    let open = opening(Arc::default(), |_, stdio| scripted(stdio, vec![Some(hello())], Arc::default()));
    let provider = started(open).await;
    let asked = tokio::time::Instant::now();

    let started = tokio::time::timeout(
        ANSWERED_WITHIN * 2,
        provider.start(&"i".into(), &WorkerBuilds::default(), Some(&a_ticket())),
    )
    .await;
    let Err(ProviderError::Io { source, .. }) = started.expect("no time limit") else { panic!("answered") };

    assert_eq!(source.kind(), io::ErrorKind::TimedOut);
    assert_eq!(asked.elapsed(), ANSWERED_WITHIN);
}

fn script(dir: &Path, then: &str) -> Open {
    let reply = frame::encode(&ProviderFrame::Reply { id: 1, outcome: hello() }).unwrap();
    let reply = String::from_utf8(reply).unwrap();
    let pid = dir.join("pid");
    let script = format!("echo $$ > {}; read -r hello; printf '%s' '{reply}'; {then}", pid.display());
    process(
        ProviderCommand { program: Program::At("/bin/sh".into()), args: vec!["-c".into(), script] },
        MachineEnvironment::only(&[]),
    )
}

fn pid(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join("pid")).unwrap().trim().parse().unwrap()
}

#[tokio::test]
async fn shutting_down_waits_for_a_provider_that_exits_once_its_stdin_closes() {
    let dir = tempfile::tempdir().unwrap();
    let finished = dir.path().join("finished");
    let provider = started(script(dir.path(), &format!("cat > /dev/null; : > {}", finished.display()))).await;

    // A grace far longer than the test waits, so one that waits it out rather than for the provider to exit fails.
    let shut = tokio::time::timeout(Duration::from_secs(10), provider.shut_down(Duration::from_mins(10))).await;

    shut.expect("shutting down waited out its grace for a provider that had exited");
    assert!(finished.exists(), "it should have finished by itself");
    assert!(!process::testing::is_running(pid(dir.path())));
}

#[tokio::test]
async fn shutting_down_ends_a_provider_that_ignores_its_stdin_closing() {
    let dir = tempfile::tempdir().unwrap();
    let provider = started(script(dir.path(), "while :; do sleep 0.05; done")).await;
    let pid = pid(dir.path());
    assert!(process::testing::is_running(pid), "the provider is running");

    provider.shut_down(Duration::from_millis(100)).await;

    assert!(!process::testing::is_running(pid), "it should have been ended");
}

#[tokio::test]
async fn a_provider_that_exits_leaving_its_stdout_open_isnt_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let helpers = dir.path().join("helpers");
    // Exits on the request after hello, leaving something it started holding its stdout, in its process group.
    let then = format!("read -r request; sleep 100 & echo $$ >> {}; exit", helpers.display());
    let provider = started(script(dir.path(), &then)).await;

    let stopped = tokio::time::timeout(Duration::from_secs(10), provider.end_worker(&"i".into())).await;

    let Ok(Err(ProviderError::Io { source, .. })) = stopped else { panic!("{stopped:?}") };
    assert_eq!(source.kind(), io::ErrorKind::BrokenPipe);
    for group in std::fs::read_to_string(&helpers).unwrap().lines() {
        process::signal_group(group.parse().unwrap(), process::Signal::Kill);
    }
}

/// It runs on tokio's paused clock, which a shut down that waited for the hello's time limit would move to it.
#[tokio::test(start_paused = true)]
async fn shutting_down_gives_up_on_a_hello_in_flight_and_starts_no_more_programs() {
    let opens = Arc::new(AtomicUsize::new(0));
    let open = opening(opens.clone(), |_, stdio| scripted(stdio, vec![], Arc::default()));
    let provider = Arc::new(linked("slow", HELLO_WITHIN, open));
    let hello = tokio::spawn({
        let provider = provider.clone();
        async move { provider.say_hello().await }
    });
    let opened = || opens.load(Ordering::SeqCst) > 0;
    waiting::task::until(Duration::from_secs(10), "the provider was never started for the hello", opened).await;
    let asked = tokio::time::Instant::now();

    provider.shut_down(PROGRAM_GRACE).await;

    assert_eq!(asked.elapsed(), Duration::ZERO, "it waited for the hello");
    let Err(ProviderError::Io { source, .. }) = hello.await.unwrap() else { panic!("it said hello") };
    assert_eq!(source.kind(), io::ErrorKind::Interrupted);
    assert!(provider.end_worker(&"i".into()).await.is_err());
    assert_eq!(opens.load(Ordering::SeqCst), 1, "nothing started it again");
}

/// The reply is one a newer provider could send after a rollback.
#[tokio::test(start_paused = true)]
async fn a_reply_this_hub_cant_read_fails_its_request_rather_than_leaving_it_waiting() {
    let open = opening(Arc::default(), |_, stdio| async move {
        let (reader, mut writer) = tokio::io::split(stdio);
        let mut lines = BufReader::new(reader).lines();
        let call: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let reply = ProviderFrame::Reply { id: call["id"].as_u64().unwrap(), outcome: hello() };
        writer.write_all(&frame::encode(&reply).unwrap()).await.unwrap();
        let call: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let reply =
            format!("{{\"frame\":\"reply\",\"id\":{},\"response\":{{\"result\":\"from_later\"}}}}\n", call["id"]);
        writer.write_all(reply.as_bytes()).await.unwrap();
        while let Ok(Some(_)) = lines.next_line().await {}
    });
    let provider = started(open).await;
    let asked = tokio::time::Instant::now();

    let started = provider.start(&"i".into(), &WorkerBuilds::default(), Some(&a_ticket())).await;

    let Err(ProviderError::Answered(e)) = started else { panic!("{started:?}") };
    assert_eq!(e.code, ErrorCode::Worker, "{e:?}");
    assert!(asked.elapsed() < ANSWERED_WITHIN, "it waited for the time limit");
}

pub(super) fn a_ticket() -> protocol::dialing::WorkerTicket {
    String::new().into()
}
