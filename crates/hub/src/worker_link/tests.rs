use std::os::unix::process::CommandExt;
use std::path::Path;

use github::{Github, PullRequestState, PullRequests, Script, StandIn};
use process::ProcessRecord;
use protocol::client::HubStart;
use protocol::client::tool_servers::ToolServerAdd;
use protocol::frame;
use protocol::model::{self, GitFile, ToolServerAuthGiven};
use protocol::paths::WORKER_RECORD_FILE;
use protocol::worker::{
    AskId, AskOutcome, AskReply, CancelSetup, GitCredentialSet, GitStatus, GithubCredential, PullRequestAnswer,
    ToolServersSet, WorkerAsk, WorkerCall, WorkerOutcome, WorkerRequest,
};
use providers::local::{LocalConfig, LocalProvider};

use super::*;
use crate::hub::HubDirs;
use crate::hub::tests::{NO_GITHUB, pushed, reading_as_ada, serving};
use crate::incoming::Endpoints;
use crate::provider_set::ProviderSet;
use crate::store::tests::store_with_session;
use crate::timers::Timers;

fn a_workspace() -> Serves {
    Serves::Workspace { id: "w".into(), project: "r".into() }
}

fn provider_running(dir: &Path, script: &str) -> Arc<dyn Provider> {
    let exe = dir.join("worker");
    process::testing::write_program(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
    Arc::new(LocalProvider::new(LocalConfig {
        worker_exe: exe,
        instances_dir: dir.join("instances"),
        workspaces_root: dir.join("workspaces"),
        clones_dir: dir.join("clones"),
        worker_logs_dir: dir.join("worker-logs"),
        environment: process::Environment::NONE,
        dials: false,
        hub_address_file: None,
    }))
}

/// Its repository's address has been read, so a worker isn't asked for it between the calls these tests spell out.
fn hub_using(dir: &Path, provider: &Arc<dyn Provider>) -> Arc<Hub> {
    hub_timed(dir, provider, &Timers::DEFAULT)
}

fn hub_reading(dir: &Path, provider: &Arc<dyn Provider>, api: String) -> Arc<Hub> {
    let store = Arc::new(store_with_session(dir));
    store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let address = model::RepoUrl::try_from("https://github.com/example/project".to_string()).unwrap();
    store.read_repo_url(&"repo-r".into(), "/repo", Some(&address)).unwrap();
    let providers = ProviderSet::only(provider.clone());
    let github = Github::new(github::GithubConfig::at(api));
    let (dirs, timers) = (HubDirs::in_dir(dir), Timers::FOR_TESTS);
    let endpoints = Arc::new(Endpoints::in_dir(dir, Arc::clone(&store)));
    let hub = Arc::new(Hub::new(
        Build::UNSTAMPED,
        store,
        dirs,
        &endpoints,
        providers,
        github,
        crate::machine_environment::MachineEnvironment::only(&[]),
        Vec::new(),
        HubStart::ByHand,
        &timers,
    ));
    hub.keep_branches_as_read(&"w".into(), pushed("head-7", "head-7", (0, 0)), 1_000);
    reading_as_ada(&hub);
    crate::hub::linked_on_github(&hub, &address);
    hub
}

fn hub_timed(dir: &Path, provider: &Arc<dyn Provider>, timers: &Timers) -> Arc<Hub> {
    let store = Arc::new(store_with_session(dir));
    store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    store.read_repo_url(&"repo-r".into(), "/repo", None).unwrap();
    let providers = ProviderSet::only(provider.clone());
    let github = Github::new(github::GithubConfig::at(NO_GITHUB.to_string()));
    let endpoints = Arc::new(Endpoints::in_dir(dir, Arc::clone(&store)));
    Arc::new(Hub::new(
        Build::UNSTAMPED,
        store,
        HubDirs::in_dir(dir),
        &endpoints,
        providers,
        github,
        crate::machine_environment::MachineEnvironment::only(&[]),
        Vec::new(),
        HubStart::ByHand,
        timers,
    ))
}

fn frames_in(dir: &Path, frames: &[(&str, WorkerFrame)]) {
    for (name, frame) in frames {
        std::fs::write(dir.join(name), frame::encode(frame).unwrap()).unwrap();
    }
}

#[tokio::test]
async fn a_worker_refused_its_instance_leaves_the_one_serving_it_running() {
    let dir = tempfile::tempdir().unwrap();
    let refusal = WorkerFrame::Reply {
        id: 1,
        outcome: WorkerOutcome::Error(ApiError::new(ErrorCode::Conflict, "another worker is serving it")),
    };
    frames_in(dir.path(), &[("refusal", refusal)]);
    let provider = provider_running(
        dir.path(),
        &format!("read call\ncat '{}'\ncat >/dev/null", dir.path().join("refusal").display()),
    );
    let instance_id: InstanceId = "w".into();
    provider.create(&instance_id, None, None).await.unwrap();
    let mut serving = std::process::Command::new("sleep").arg("100").process_group(0).spawn().unwrap();
    ProcessRecord::write(&dir.path().join("instances/i").join(WORKER_RECORD_FILE), serving.id()).unwrap();
    let hub = hub_using(dir.path(), &provider);

    let opened = WorkerLink::open(
        hub,
        provider,
        a_workspace(),
        instance_id,
        Some(&dir.path().join("logs/i.log")),
        Opening::Started,
    )
    .await;

    assert!(matches!(&opened, Err(e) if e.code == ErrorCode::Conflict), "{:?}", opened.err());
    assert!(serving.try_wait().unwrap().is_none(), "the worker serving the instance was ended");
    serving.kill().unwrap();
    serving.wait().unwrap();
}

/// The reply is one a newer worker could send after a rollback.
#[tokio::test]
async fn a_reply_this_hub_cant_read_fails_its_call_rather_than_leaving_it_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let reply = r#"{"frame":"reply","id":1,"response":{"result":"from_a_newer_worker"}}"#;
    let provider = provider_running(dir.path(), &format!("read call\necho '{reply}'\ncat >/dev/null"));
    let instance_id: InstanceId = "w".into();
    provider.create(&instance_id, None, None).await.unwrap();
    // A time limit far longer than the test waits, so a call that waits for it rather than failing fails the test.
    let hub = hub_timed(dir.path(), &provider, &Timers { hello_within: Duration::from_mins(10), ..Timers::DEFAULT });

    let log = dir.path().join("logs/i.log");
    let opening = WorkerLink::open(hub, provider, a_workspace(), instance_id, Some(&log), Opening::Started);
    let opened = tokio::time::timeout(Duration::from_secs(10), opening).await.expect("it waited for the time limit");

    let Err(e) = opened else { panic!("the hello's reply was read") };
    assert_eq!(e.code, ErrorCode::Worker, "{e:?}");
}

#[tokio::test]
async fn a_reply_of_another_kind_than_its_request_is_answered_with_fails_its_call() {
    let link = WorkerLink::answering(|_| Some(Ok(WorkerResponse::Ok)));

    let status = link.call(GitStatus { path: "/w".into(), archive_checkout: None }).await;
    let cancelled = link.call(CancelSetup).await;

    assert_eq!(status.map_err(|e| e.code), Err(ErrorCode::Worker));
    assert_eq!(cancelled, Ok(()));
}

#[tokio::test]
async fn a_worker_that_chose_another_version_is_not_used() {
    let dir = tempfile::tempdir().unwrap();
    let reply = r#"{"frame":"reply","id":1,"response":{"result":"hello","protocol_version":9999}}"#;
    let provider = provider_running(dir.path(), &format!("read call\necho '{reply}'\ncat >/dev/null"));
    let instance_id: InstanceId = "w".into();
    provider.create(&instance_id, None, None).await.unwrap();
    let hub = hub_using(dir.path(), &provider);

    let opened = WorkerLink::open(
        hub,
        provider,
        a_workspace(),
        instance_id,
        Some(&dir.path().join("logs/i.log")),
        Opening::Started,
    )
    .await;

    let Err(e) = opened else { panic!("it was used") };
    assert_eq!(e.code, ErrorCode::VersionMismatch, "{e:?}");
}

/// The hub then asks the worker how many files are uncommitted, so its answer waits on the worker answering that.
#[tokio::test]
async fn a_worker_asking_for_its_pull_request_is_answered_once_it_has_answered_the_calls_that_takes() {
    let dir = tempfile::tempdir().unwrap();
    let pull_requests = PullRequests::default();
    pull_requests.set(7, PullRequestState::Open);
    let github = StandIn::with(Script { pull_requests: Some(pull_requests), ..Script::default() }).await;
    let file = GitFile { path: "a".into(), orig_path: None, status: ".M".into() };
    let status = WorkerResponse::GitStatus(model::GitStatus { files: vec![file], ..model::GitStatus::default() });
    frames_in(
        dir.path(),
        &[
            (
                "ask",
                WorkerFrame::Ask {
                    operation_id: None,
                    id: AskId::new(9),
                    session_id: "s".into(),
                    ask: WorkerAsk::PullRequest,
                },
            ),
            ("status", WorkerFrame::Reply { id: 4, outcome: WorkerOutcome::Response(status) }),
        ],
    );
    let d = dir.path().display();
    // Once it's the workspace's worker, which is the one a read asks.
    let script = format!(
        "{}while [ ! -e '{d}/go' ]; do sleep 0.05; done\ncat '{d}/ask'\nread -r call\ncat '{d}/status'\n{}",
        greeted(dir.path(), WorkerOutcome::Response(WorkerResponse::Ok)),
        answer_to_file(dir.path())
    );
    let provider = provider_running(dir.path(), &script);
    provider.create(&"w".into(), None, None).await.unwrap();
    let hub = hub_reading(dir.path(), &provider, github.api());

    let link = WorkerLink::open(
        hub.clone(),
        provider,
        a_workspace(),
        "w".into(),
        Some(&dir.path().join("logs/i.log")),
        Opening::Started,
    )
    .await
    .unwrap();
    serving(&hub, &link);
    std::fs::write(dir.path().join("go"), "").unwrap();

    let answer = answered(dir.path()).await;
    let AskOutcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: Some(pr) })) = answer.outcome
    else {
        panic!("not the pull request: {answer:?}")
    };
    assert_eq!((answer.answer, pr.pull_request.number.get(), pr.local.uncommitted), (AskId::new(9), 7, 1));
    link.kill();
}

/// The ask is one a newer worker could send after a rollback.
#[tokio::test]
async fn an_ask_this_hub_cant_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let ask = r#"{"frame":"ask","id":9,"session_id":{"newer":true},"ask":{"method":"pull_request"}}"#;
    let greeted = greeted(dir.path(), WorkerOutcome::Response(WorkerResponse::Ok));
    let script = format!("{greeted}echo '{ask}'\n{}", answer_to_file(dir.path()));
    let provider = provider_running(dir.path(), &script);
    provider.create(&"w".into(), None, None).await.unwrap();
    let hub = hub_using(dir.path(), &provider);

    let link = WorkerLink::open(
        hub,
        provider,
        a_workspace(),
        "w".into(),
        Some(&dir.path().join("logs/i.log")),
        Opening::Started,
    )
    .await
    .unwrap();

    let answer = answered(dir.path()).await;
    assert_eq!(answer.answer, AskId::new(9));
    assert!(matches!(&answer.outcome, AskOutcome::Error(e) if e.code == ErrorCode::Unsupported), "{answer:?}");
    link.kill();
}

/// The worker answers the hello only once it has read both sets, so a hub that waited for the hello's answer before
/// it queued them would fail.
#[tokio::test]
async fn a_local_worker_is_set_the_machine_login_and_tool_servers_right_behind_its_hello_before_anything_else() {
    let dir = tempfile::tempdir().unwrap();

    let (link, credential) = greeted_link(dir.path(), WorkerOutcome::Response(WorkerResponse::Ok)).await;
    let cancelled = link.call(CancelSetup).await;

    let call = |name: &str| frame::decode::<WorkerCall>(&std::fs::read(dir.path().join(name)).unwrap()).unwrap();
    let set = WorkerRequest::GitCredentialSet(GitCredentialSet { credential });
    assert_eq!(call("set"), WorkerCall { id: 2, request: set });
    let servers = call("servers");
    let WorkerCall { id: 3, request: WorkerRequest::ToolServersSet(ToolServersSet { servers }) } = servers else {
        panic!("not the tool servers: {servers:?}")
    };
    assert_eq!(servers.iter().map(|server| server.label.as_str()).collect::<Vec<_>>(), ["Docs"]);
    assert_eq!(call("next"), WorkerCall { id: 4, request: WorkerRequest::CancelSetup });
    assert_eq!(cancelled, Ok(()));
    link.kill();
}

async fn greeted_link(dir: &Path, set_answer: WorkerOutcome) -> (Arc<WorkerLink>, GithubCredential) {
    let done = WorkerFrame::Reply { id: 4, outcome: WorkerOutcome::Response(WorkerResponse::Ok) };
    frames_in(dir, &[("done", done)]);
    let d = dir.display();
    let next = format!("read -r next\nprintf '%s\\n' \"$next\" > '{d}/next'\ncat '{d}/done'\ncat >/dev/null");
    let provider = provider_running(dir, &format!("{}{next}", greeted(dir, set_answer)));
    provider.create(&"w".into(), None, None).await.unwrap();
    // Short, so a hub that waits for the hello's answer before it sets the credential fails soon.
    let hub = hub_timed(dir, &provider, &Timers { hello_within: Duration::from_secs(2), ..Timers::DEFAULT });
    let docs = ToolServerAdd {
        id: "t".into(),
        name: "Docs".into(),
        url: "https://mcp.example.com/mcp".into(),
        auth: ToolServerAuthGiven::Neither,
    };
    hub.tool_server_add(docs).await.unwrap();
    let credential = GithubCredential::MachineLogin;
    let log = dir.join("logs/i.log");
    let opening = WorkerLink::open(hub, provider, a_workspace(), "w".into(), Some(&log), Opening::Started);
    let opened = tokio::time::timeout(Duration::from_secs(5), opening).await.expect("the link to open");
    (opened.unwrap(), credential)
}

fn greeted(dir: &Path, set: WorkerOutcome) -> String {
    let hello = WorkerResponse::Hello(HelloReply {
        durable_retries_v1: false,
        streams: false,
        protocol_version: versions::WORKERS.newest,
        build: None,
        reports_what_it_holds: false,
        takes_history: Vec::new(),
    });
    frames_in(
        dir,
        &[
            ("hello", WorkerFrame::Reply { id: 1, outcome: WorkerOutcome::Response(hello) }),
            ("set-answer", WorkerFrame::Reply { id: 2, outcome: set }),
            ("servers-answer", WorkerFrame::Reply { id: 3, outcome: WorkerOutcome::Response(WorkerResponse::Ok) }),
        ],
    );
    let d = dir.display();
    let keep = |name: &str| format!("read -r {name}\nprintf '%s\\n' \"${name}\" > '{d}/{name}'\n");
    format!(
        "read -r call\n{}{}cat '{d}/hello'\ncat '{d}/set-answer'\ncat '{d}/servers-answer'\n",
        keep("set"),
        keep("servers")
    )
}

fn answer_to_file(dir: &Path) -> String {
    let d = dir.display();
    format!(
        "read -r answer\nprintf '%s\\n' \"$answer\" > '{d}/answered.tmp'\nmv '{d}/answered.tmp' '{d}/answered'\ncat >/dev/null"
    )
}

async fn answered(dir: &Path) -> AskAnswer {
    let answered = dir.join("answered");
    waiting::task::until(Duration::from_secs(10), "no answer came", || answered.exists()).await;
    frame::decode(&std::fs::read(&answered).unwrap()).unwrap()
}
