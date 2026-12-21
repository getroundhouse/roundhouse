use std::path::PathBuf;

use protocol::frame;
use protocol::provider::machines::GithubCredentials;
use protocol::provider::{HelloReply, PROVIDER_PROTOCOL_VERSION, ProviderFrame, ProviderOutcome, ProviderResponse};
use providers::local::{LocalConfig, LocalProvider};
use providers::{Capabilities, ProviderError, WorkerBinary};

use super::*;
use crate::Timers;
use crate::provider_link::Protocol;
use crate::provider_link::tests::{provider_making, provider_that_cant_start};
use crate::published_providers::PublishedProviders;
use crate::published_providers::tests::nowhere;
use crate::published_workers::PublishedWorkers;
use crate::published_workers::tests::{AMD, ARM};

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

fn stand_in(dir: &Path, name: &str) -> PathBuf {
    stand_in_with(dir, name, Capabilities::default())
}

/// A program that says hello with `capabilities`, and answers nothing after.
fn stand_in_with(dir: &Path, name: &str, capabilities: Capabilities) -> PathBuf {
    let hello = ProviderResponse::Hello(HelloReply {
        info: None,
        protocol_version: PROVIDER_PROTOCOL_VERSION,
        provider: name.into(),
        build: "test".into(),
        capabilities,
        environment: providers::WorkerEnvironment::default(),
    });
    let reply = frame::encode(&ProviderFrame::Reply { id: 1, outcome: ProviderOutcome::Response(hello) }).unwrap();
    let path = dir.join(name);
    let reply = String::from_utf8(reply).unwrap();
    process::testing::write_program(
        &path,
        format!("#!/bin/sh\nread -r hello\nprintf '%s' '{reply}'\ncat > /dev/null\n"),
    )
    .unwrap();
    path
}

pub(crate) fn loaded(dir: &Path, file: Option<String>) -> ProviderSet {
    let path = dir.join("providers.json");
    if let Some(file) = file {
        std::fs::write(&path, file).unwrap();
    }
    load(dir, &path, &Arc::new(PublishedProviders::new(nowhere(), None, dir.join("providers"))), Protocol::One)
}

pub(crate) fn load(dir: &Path, file: &Path, providers: &Arc<PublishedProviders>, protocol: Protocol) -> ProviderSet {
    load_within(dir, file, providers, protocol, Timers::DEFAULT.provider_hello_within)
}

fn load_within(
    dir: &Path,
    file: &Path,
    providers: &Arc<PublishedProviders>,
    protocol: Protocol,
    within: std::time::Duration,
) -> ProviderSet {
    let making = Making {
        hub_id: "h".into(),
        build: Build::UNSTAMPED,
        protocol,
        provider_hello_within: within,
        environment: process::testing::WholeEnvironment::for_a_test(dir)
            .given()
            .with("ROUNDHOUSE_TEST_PROVIDER_ARGV", dir.join("argv")),
        workers: Arc::new(PublishedWorkers::none()),
        providers: providers.clone(),
    };
    ProviderSet::load(local(dir), file, making, &crate::store::tests::open_in(dir)).unwrap()
}

pub(crate) const RECORDING: &str = env!("CARGO_BIN_FILE_RECORDING_PROVIDER_recording_provider");

pub(crate) fn recording_args(dir: &Path) -> Vec<String> {
    let mut args = vec!["--provider-two".to_owned()];
    for name in ["worker", "instances", "workspaces-root", "clones", "made", "tickets"] {
        args.extend([format!("--{name}"), dir.join(name).to_str().unwrap().to_owned()]);
    }
    args
}

pub(crate) fn assert_one_launch(dir: &Path, args: &[String]) {
    let received = std::fs::read(dir.join("argv")).unwrap();
    let expected = format!("{}\0", args.join("\0"));
    assert_eq!(received, expected.as_bytes());
}

/// The same custom command path as a saved provider, with a private provider store beside the test hub's.
pub(crate) fn recording(dir: &Path) -> ProviderSet {
    let dir = dir.join("recording-provider");
    std::fs::create_dir_all(&dir).unwrap();
    recording_within(&dir, &recording_args(&dir), Timers::DEFAULT.provider_hello_within)
}

pub(super) fn recording_within(dir: &Path, args: &[String], within: std::time::Duration) -> ProviderSet {
    let path = dir.join("providers.json");
    let file = serde_json::json!({"providers": [{"name": "elsewhere", "program": RECORDING, "args": args}]});
    std::fs::write(&path, file.to_string()).unwrap();
    let providers = Arc::new(PublishedProviders::new(nowhere(), None, dir.join("providers")));
    load_within(dir, &path, &providers, Protocol::Two, within)
}

#[tokio::test]
async fn the_host_opens_the_custom_child_on_provider_two_and_keeps_local_in_process() {
    let dir = tempfile::tempdir().unwrap();
    let set = recording(dir.path());
    let child = set.program(&"elsewhere".into()).unwrap();
    assert!(set.program(&"local".into()).is_none());
    assert!(set.get(&"local".into()).is_some());
    assert!(set.leaves_github_to_machine(&"elsewhere".into()));
    assert_eq!(set.github_credentials(&"local".into()), Some(GithubCredentials::Machine));
    assert_eq!(set.github_credentials(&"elsewhere".into()), None);
    assert_eq!(set.github_credentials(&"gone".into()), None);

    child.environment().await.unwrap();

    let binding = std::fs::read_to_string(dir.path().join("recording-provider/made.binding")).unwrap();
    assert_eq!(binding.split_once(' ').unwrap().1, format!("h {}", Build::UNSTAMPED.version()));
    assert!(!set.leaves_github_to_machine(&"elsewhere".into()));
    assert_eq!(set.github_credentials(&"elsewhere".into()), Some(GithubCredentials::Supplied));
    set.shut_down().await;
    assert_eq!(set.github_credentials(&"elsewhere".into()), None);
}

fn default_name(set: &ProviderSet) -> Result<String, ApiError> {
    set.for_new_workspace().map(|(name, provider)| {
        assert_eq!(provider.name(), name.as_str(), "the provider it names");
        name.to_string()
    })
}

#[tokio::test]
async fn without_a_file_there_is_only_the_local_provider() {
    let dir = tempfile::tempdir().unwrap();
    let set = loaded(dir.path(), None);
    assert_eq!(default_name(&set).unwrap(), "local");
    assert!(set.get(&"local".into()).is_some());
}

#[tokio::test]
async fn a_legacy_entry_cannot_grant_a_provider_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let program = stand_in(dir.path(), "vm");
    let file = serde_json::json!({"providers": [
        {"name": "vms", "program": program},
        {"name": "keyed", "program": program, "set_up_github": false},
    ]});
    let set = loaded(dir.path(), Some(file.to_string()));

    for name in ["local", "vms", "keyed", "gone"] {
        assert!(set.leaves_github_to_machine(&name.into()));
    }
}

#[tokio::test]
async fn new_workspaces_go_to_the_provider_the_file_makes_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let program = stand_in(dir.path(), "vm");
    let file = serde_json::json!({"default": "vms", "providers": [{"name": "vms", "program": program}]});
    let set = loaded(dir.path(), Some(file.to_string()));
    assert_eq!(default_name(&set).unwrap(), "vms", "named as the file names it");
    assert!(set.get(&"local".into()).is_some(), "the local provider is still there for workspaces made on it");
    set.say_hello().await;
    assert_eq!(set.programs[0].name(), "vms");
    set.shut_down().await;
}

#[tokio::test]
async fn a_provider_whose_program_wont_start_is_kept_and_fails_until_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let file =
        serde_json::json!({"default": "vms", "providers": [{"name": "vms", "program": dir.path().join("none")}]});
    let set = loaded(dir.path(), Some(file.to_string()));
    set.say_hello().await;

    assert_eq!(default_name(&set).unwrap(), "vms", "new workspaces don't go local instead");
    let listed = set.get(&"vms".into()).unwrap().list().await;
    assert!(matches!(listed, Err(ProviderError::Io { .. })), "{listed:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn an_entry_that_names_a_published_provider_runs_the_one_the_hub_fetches() {
    use crate::published_providers::tests::{Publishing, kept_in, stand_in};

    let dir = tempfile::tempdir().unwrap();
    let capabilities = Capabilities { targets: vec![ARM.into()], features: vec![providers::Feature::ProjectGithub] };
    let at = stand_in_with(dir.path(), "vm", capabilities);
    let runs = format!("exec '{}'", at.display());
    let published = Publishing::new().provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION, &stand_in("vm", &runs));
    let (server, released) = published.serve();
    let path = dir.path().join("providers.json");
    let file = serde_json::json!({"default": "vms", "providers": [{"name": "vms", "provider": "vm"}]});
    std::fs::write(&path, file.to_string()).unwrap();
    let set = load(dir.path(), &path, &Arc::new(kept_in(released, &dir.path().join("providers"))), Protocol::One);
    assert!(server.asked().is_empty(), "nothing is fetched until the provider starts");
    assert!(set.leaves_github_to_machine(&"vms".into()));

    let targets = set.machine_targets().await;

    assert_eq!(targets, [ARM.into()], "as the provider the hub fetched said in its hello");
    assert!(!set.leaves_github_to_machine(&"vms".into()));
    assert_eq!(set.github_credentials(&"vms".into()), Some(GithubCredentials::Supplied));
    assert!(set.leaves_github_to_machine(&"local".into()));
    let asked = server.asked();
    assert!(asked.iter().any(|path| path == "providers/vm/0.1.5/linux-arm64/provider.tar.gz"), "{asked:?}");
    set.shut_down().await;
    assert_eq!(set.github_credentials(&"vms".into()), None);
}

#[tokio::test]
async fn an_entry_that_names_both_a_published_provider_and_a_program_or_neither_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = serde_json::json!({"default": "vms", "providers": [
        {"name": "both", "provider": "vm", "program": "/bin/vm"},
        {"name": "neither"},
    ]});
    let set = loaded(dir.path(), Some(file.to_string()));

    assert!(set.get(&"both".into()).is_none());
    assert!(set.get(&"neither".into()).is_none());
    assert!(set.programs.is_empty());
    assert!(default_name(&set).is_err(), "new workspaces go nowhere, since their provider isn't set up");
}

#[tokio::test]
async fn a_file_that_doesnt_parse_leaves_no_provider_for_new_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let set = loaded(dir.path(), Some(r#"{"default": "vms", "providers": [{"nme": "vms"}]}"#.into()));
    let refused = default_name(&set).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert!(refused.message.contains("didn't parse"), "{}", refused.message);
    assert!(set.get(&"local".into()).is_some(), "local workspaces still work");
}

#[tokio::test]
async fn a_default_that_isnt_set_up_leaves_no_provider_for_new_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let set = loaded(dir.path(), Some(r#"{"default": "vms"}"#.into()));
    assert_eq!(default_name(&set).unwrap_err().code, ErrorCode::Unavailable);
}

/// The checksums let a provider tell whether an instance holds the worker already. One the hub can't read is left out.
#[tokio::test]
async fn the_file_names_the_worker_builds_for_other_machines_with_their_checksums() {
    let dir = tempfile::tempdir().unwrap();
    let worker = dir.path().join("linux-roundhoused");
    std::fs::write(&worker, "a linux worker").unwrap();
    let file = serde_json::json!({"workers": [
        {"target": "aarch64-unknown-linux-gnu", "path": worker},
        {"target": "x86_64-unknown-linux-gnu", "path": dir.path().join("missing")},
    ]});

    let set = loaded(dir.path(), Some(file.to_string()));

    let expected = WorkerBinary {
        target: "aarch64-unknown-linux-gnu".into(),
        path: worker.to_string_lossy().into_owned(),
        sha256: "d9b8a662b18f6103eb2f4eae615868208ea5b44b00ab571fc8ad6582480597e2".into(),
    };
    assert_eq!(set.workers().files, [expected]);
    assert!(loaded(tempfile::tempdir().unwrap().path(), None).workers().files.is_empty(), "without a file");
}

/// None has said hello when it's asked, as when a hub looks for an update as it starts.
#[tokio::test]
async fn the_machines_its_providers_make_are_asked_of_each_and_one_that_cant_start_counts_for_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut set = ProviderSet::only(local(dir.path()));
    set.add("arm".into(), provider_making("arm", vec![ARM.into()]));
    set.add("broken".into(), provider_that_cant_start("broken"));
    set.add("both".into(), provider_making("both", vec![ARM.into(), AMD.into()]));

    assert_eq!(set.machine_targets().await, [ARM.into(), AMD.into()]);
    assert!(set.leaves_github_to_machine(&"both".into()));
}

#[tokio::test]
async fn a_hub_edit_keeps_the_original_program_and_access_rules_across_restarts() {
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::model::ProviderSettings;
    let dir = tempfile::tempdir().unwrap();
    let initial =
        r#"{"providers":[{"name":"original","program":"/opt/worker","args":["--offline"],"set_up_github":false}]}"#;
    let set = loaded(dir.path(), Some(initial.into()));
    let settings =
        ProviderSettings { project: Some("one".into()), label: Some("Linux sandbox".into()), ..Default::default() };
    let add = ChangeProvider {
        name: "linux".into(),
        expected: None,
        change: ProviderChange::AddMicrosandbox { settings: settings.clone() },
    };
    let set = set.edited(&add).unwrap();
    let store = crate::store::tests::open_in(dir.path());
    store.add_project(&"one".into(), &"repo-one".into(), "one", "/one", 0).unwrap();
    store.save_provider(&add).unwrap().unwrap();
    assert!(set.available(&add.name, &"one".into()));
    assert!(!set.available(&add.name, &"two".into()));
    assert!(set.edited(&add).is_err());
    let set = loaded(dir.path(), None);
    assert_eq!(set.settings(&add.name), settings);
    assert!(set.leaves_github_to_machine(&"original".into()));
    let file = dir.path().join("providers.json");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), initial);
    let config = store.provider_configuration().unwrap().unwrap();
    assert_eq!(config.providers[0].program.as_deref(), Some("/opt/worker"));
    assert_eq!(config.providers[0].args, ["--offline"]);
    assert_eq!(config.providers[1].args, ["serve"]);
    let remove = ChangeProvider { change: ProviderChange::Remove, ..add.clone() };
    assert!(set.edited(&remove).unwrap().get(&add.name).is_none());
    store.save_provider(&remove).unwrap().unwrap();
    std::fs::write(file, "{").unwrap();
    let again = loaded(dir.path(), None);
    assert!(again.get(&add.name).is_none());
    assert!(again.get(&"original".into()).is_some());
}

#[tokio::test]
async fn a_project_can_follow_the_hub_or_pin_a_provider_within_its_scope() {
    use protocol::model::MachineSettings;
    let dir = tempfile::tempdir().unwrap();
    let set=loaded(dir.path(), Some(r#"{"default":"shared","providers":[{"name":"shared","provider":"microsandbox"},{"name":"private","provider":"microsandbox"}],"settings":{"private":{"project":"one"}}}"#.to_owned()));
    let mut project = protocol::fixtures::project("one");
    let chosen = |p: &protocol::model::Project| set.for_project(p, None).map(|(name, _)| name.to_string());
    assert_eq!(chosen(&project).unwrap(), "shared");
    project.machines.insert("private".into(), MachineSettings { preferred: true, ..Default::default() });
    assert_eq!(chosen(&project).unwrap(), "private");
    assert_eq!(set.for_project(&project, Some(&"local".into())).unwrap().0.as_str(), "local");
    project.id = "two".into();
    assert!(chosen(&project).is_err());
    let refused = set.for_project(&project, Some(&"private".into())).map(|_| ()).unwrap_err();
    assert_eq!(refused.message, "This project can’t use a provider named private. It can use local, shared.");
    assert!(set.for_project(&project, Some(&"gone".into())).is_err());
}
