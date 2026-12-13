use std::path::PathBuf;

use protocol::frame;
use protocol::provider::{HelloReply, PROVIDER_PROTOCOL_VERSION, ProviderFrame, ProviderOutcome, ProviderResponse};
use providers::local::{LocalConfig, LocalProvider};
use providers::{Capabilities, ProviderError, WorkerBinary};

use super::*;
use crate::Timers;
use crate::machine_environment::MachineEnvironment;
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
    load(dir, &path, &Arc::new(PublishedProviders::new(nowhere(), None, dir.join("providers"))))
}

fn load(dir: &Path, file: &Path, providers: &Arc<PublishedProviders>) -> ProviderSet {
    let making = Making {
        hub_id: &"h".into(),
        build: Build::UNSTAMPED,
        provider_hello_within: Timers::DEFAULT.provider_hello_within,
        machine: &MachineEnvironment::only(&[]),
        workers: &Arc::new(PublishedWorkers::none()),
        providers,
    };
    ProviderSet::load(local(dir), file, &making)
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
async fn only_the_local_provider_and_one_whose_entry_says_so_are_left_to_their_machines() {
    let dir = tempfile::tempdir().unwrap();
    let program = stand_in(dir.path(), "vm");
    let file = serde_json::json!({"providers": [
        {"name": "vms", "program": program},
        {"name": "keyed", "program": program, "set_up_github": false},
    ]});
    let set = loaded(dir.path(), Some(file.to_string()));

    assert_eq!(set.left_to_machine(), ["keyed".into(), "local".into()]);
    assert!(!set.leaves_github_to_machine(&"vms".into()));
    assert!(!set.leaves_github_to_machine(&"gone".into()), "one the hub doesn't know");
    let without = tempfile::tempdir().unwrap();
    assert_eq!(loaded(without.path(), None).left_to_machine(), ["local".into()], "without a file");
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
    let at = stand_in_with(dir.path(), "vm", Capabilities { targets: vec![ARM.into()], features: Vec::new() });
    let runs = format!("exec '{}'", at.display());
    let published = Publishing::new().provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION, &stand_in("vm", &runs));
    let (server, released) = published.serve();
    let path = dir.path().join("providers.json");
    let file = serde_json::json!({"default": "vms", "providers": [{"name": "vms", "provider": "vm"}]});
    std::fs::write(&path, file.to_string()).unwrap();
    let set = load(dir.path(), &path, &Arc::new(kept_in(released, &dir.path().join("providers"))));
    assert!(server.asked().is_empty(), "nothing is fetched until the provider starts");

    let targets = set.machine_targets().await;

    assert_eq!(targets, [ARM.into()], "as the provider the hub fetched said in its hello");
    assert!(server.asked().iter().any(|asked| asked.ends_with("-provider-vm.tar.gz")), "{:?}", server.asked());
    set.shut_down().await;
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
}
