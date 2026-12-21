use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::model::ProviderStatus;
use protocol::provider::HELLO_ANSWERED_WITHIN;
use providers::{Provider, WorkerEnvironment};
use tokio::time::{Instant, advance, pause, resume};

use super::tests::{RECORDING, assert_one_launch, load, recording_args, recording_within};
use crate::hub::tests::hub_with_provider;
use crate::provider_link::Protocol;
use crate::published_providers::PublishedProviders;
use crate::published_providers::tests::{Publishing, install_two, kept_in, nowhere};

#[tokio::test]
async fn a_custom_command_receives_the_exact_arguments_once_without_a_probe() {
    let dir = tempfile::tempdir().unwrap();
    let mut args = recording_args(dir.path());
    args.extend(["--", "--custom", "", "two words", "$HOME", "'quoted'", "one\ntwo", "--custom"].map(String::from));
    let set = recording_within(dir.path(), &args, crate::Timers::DEFAULT.provider_hello_within);

    let provider = set.program(&"elsewhere".into()).unwrap();
    assert_eq!(provider.environment().await.unwrap(), WorkerEnvironment::HUB_MACHINE);
    assert_eq!(provider.environment().await.unwrap(), WorkerEnvironment::HUB_MACHINE);
    set.shut_down().await;

    assert_one_launch(dir.path(), &args);
}

#[tokio::test]
async fn one_connection_test_of_an_old_or_incompatible_command_fails_with_one_launch() {
    // Provider 1 waits for a line. Help prints the wrong profile and an unknown option exits immediately.
    for option in [None, Some("--help"), Some("--invalid")] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("commands");
        fs::create_dir(&dir).unwrap();
        let mut args = recording_args(&dir);
        args.retain(|arg| arg != "--provider-two");
        if let Some(option) = option {
            args.push(option.into());
        }
        let set = recording_within(&dir, &args, Duration::from_millis(500));
        let child = set.program(&"elsewhere".into()).unwrap();
        let hub = Arc::new(hub_with_provider(root.path(), child.clone()));
        let test = ChangeProvider { name: "elsewhere".into(), expected: None, change: ProviderChange::Test };

        let result = waiting::task::for_signal("provider connection test", hub.change_provider(test)).await;

        assert_eq!(result.unwrap_err().code, ErrorCode::Worker);
        let state = child.state();
        assert_eq!(state.borrow().status, ProviderStatus::Failed);
        assert!(state.borrow().declared.is_none());
        assert_one_launch(&dir, &args);
        hub.shut_down_providers().await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_published_provider_opens_offline_and_checks_the_child_even_if_the_listing_matches() {
    use protocol::model::ProviderSettings;
    use providers::ProviderError;

    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let cache = dir.join("providers");
    let executable = cache.join("microsandbox/roundhouse-microsandbox");
    std::os::unix::fs::symlink(RECORDING, dir.join("recording")).unwrap();
    let script = r#"#!/bin/sh
echo "$@" >> "$0.calls"
if [ "$1" = describe ]; then
    echo '{"name":"microsandbox","providerVersion":2}'
    exit 0
fi
[ "$1" = serve ] || exit 1
exec "$HOME/recording" --provider-two --worker "$HOME/worker" --instances "$HOME/instances" \
    --workspaces-root "$HOME/workspaces-root" --clones "$HOME/clones" --made "$HOME/made" --tickets "$HOME/tickets"
"#;
    install_two(&cache, script);
    let calls = executable.with_extension("calls");
    assert_eq!(fs::read_to_string(&calls).unwrap(), "describe\n");
    let providers = Arc::new(PublishedProviders::new(nowhere(), None, cache));
    let set = load(dir, &dir.join("providers.json"), &providers, Protocol::Two);
    let add = ChangeProvider {
        name: "published".into(),
        expected: None,
        change: ProviderChange::AddMicrosandbox { settings: ProviderSettings::default() },
    };
    let set = set.edited(&add).unwrap();
    let child = set.program(&add.name).unwrap();

    assert_eq!(child.environment().await.unwrap(), WorkerEnvironment::HUB_MACHINE);
    assert_eq!(child.state().borrow().status, ProviderStatus::Connected);
    assert_eq!(fs::read_to_string(&calls).unwrap(), "describe\nserve\n");
    set.shut_down().await;

    let wrong = "#!/bin/sh\necho \"$@\" >> \"$0.calls\"\nprintf 'wrong profile'\nread -r input\n";
    process::testing::write_program(&executable, wrong).unwrap();
    let set = load(dir, &dir.join("providers.json"), &providers, Protocol::Two).edited(&add).unwrap();
    let child = set.program(&add.name).unwrap();
    let Err(ProviderError::Io { source, .. }) = child.environment().await else { panic!() };
    assert_eq!(source.get_ref().unwrap().downcast_ref::<rrpc::Error>(), Some(&rrpc::Error::Incompatible));
    assert_eq!(child.state().borrow().status, ProviderStatus::Failed);
    assert!(child.state().borrow().declared.is_none());
    assert_eq!(fs::read_to_string(&calls).unwrap(), "describe\nserve\nserve\n");
    set.shut_down().await;
}

/// The gate belongs to the test so unwinding lets even a broken installer finish.
fn published(dir: &Path, releases: crate::published_workers::ReleasedHubs) -> (super::ProviderSet, fs::File) {
    let cache = dir.join("providers");
    let gate = fs::File::create(cache.join("microsandbox.hold")).unwrap();
    gate.lock().unwrap();
    let args = recording_args(dir);
    let file = serde_json::json!({"providers": [
        {"name": "elsewhere", "provider": "microsandbox", "args": args},
        {"name": "second", "provider": "other", "args": args}
    ]});
    let path = dir.join("providers.json");
    fs::write(&path, file.to_string()).unwrap();
    (load(dir, &path, &Arc::new(kept_in(releases, &cache)), Protocol::Two), gate)
}

/// RPC deadline under test, strictly shorter than `HELLO_ANSWERED_WITHIN` so paused time can expire the client check
/// while keeping the installer's own timeout in the future.
const CHECK_DEADLINE: Duration = Duration::from_secs(5);

async fn describing(cache: &Path) -> process::ProcessRecord {
    let path = cache.join("microsandbox.new/describing");
    let child = waiting::task::wait_ok(|| process::ProcessRecord::read(&path).ok_or("describe never ran")).await;
    assert!(child.is_running());
    assert!(fetching::FolderLock::try_take(cache).unwrap().is_none());
    child
}

async fn released(cache: &Path, child: &process::ProcessRecord) {
    waiting::task::wait("the installer held the lock", || fetching::FolderLock::try_take(cache).unwrap().is_some())
        .await;
    assert!(!child.is_running(), "describe was never reaped");
}

#[tokio::test]
async fn a_timed_out_client_check_releases_the_installer_for_another_published_provider() {
    use protocol::client::providers::ProvidersClient;

    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let cache = dir.join("providers");
    let binary = fs::read(RECORDING).unwrap();
    install_two(&cache, &binary);
    let listing = cache.join("microsandbox/listed.json");
    let kept = fs::read(&listing).unwrap();
    let (server, releases) = Publishing::new()
        .downloaded(&cache, "microsandbox", "0.1.8", &binary)
        .downloaded(&cache, "other", "0.1.8", &binary)
        .serve();
    let hub_dir = dir.join("hub");
    fs::create_dir(&hub_dir).unwrap();
    let (set, _gate) = published(dir, releases);
    let slow = set.program(&"elsewhere".into()).unwrap();
    let hub = Arc::new(hub_with_provider(&hub_dir, slow.clone()));
    let client = ProvidersClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));

    let started = Instant::now();
    let check = client.test("elsewhere".into()).until((started + CHECK_DEADLINE).into_std()).enqueue().unwrap();
    let child = describing(&cache).await;
    pause();
    advance(CHECK_DEADLINE).await;
    // Keep tokio's clock paused below `HELLO_ANSWERED_WITHIN` while waiting for the lock to free, so only dropping
    // the timed-out check can interrupt `describe`; the installer's own timeout cannot fire while paused.
    assert_eq!(check.await, Err(rrpc::Error::Timeout));
    let lock_dir = cache.clone();
    tokio::task::spawn_blocking(move || {
        waiting::thread::wait("the installer held the lock", || {
            fetching::FolderLock::try_take(&lock_dir).unwrap().is_some()
        });
    })
    .await
    .unwrap();
    assert!(!child.is_running(), "describe was never reaped");
    resume();

    let other = set.program(&"second".into()).unwrap();
    assert_eq!(
        waiting::task::for_signal("other provider environment", other.environment()).await.unwrap(),
        WorkerEnvironment::HUB_MACHINE
    );
    assert_eq!(other.state().borrow().status, ProviderStatus::Connected);
    assert_eq!(slow.state().borrow().status, ProviderStatus::Failed);
    assert!(slow.state().borrow().declared.is_none());
    assert_eq!(fs::read(listing).unwrap(), kept);
    for name in ["microsandbox.new", "microsandbox.tar.gz", "microsandbox.tar.gz.part"] {
        assert!(!cache.join(name).try_exists().unwrap(), "left {name}");
    }
    assert!(!server.asked().iter().any(|name| name.ends_with(".tar.gz")));
    set.shut_down().await;

    let offline = Arc::new(PublishedProviders::new(nowhere(), None, cache));
    let set = load(dir, &dir.join("providers.json"), &offline, Protocol::Two);
    let kept = set.program(&"elsewhere".into()).unwrap();
    assert_eq!(
        waiting::task::for_signal("kept provider environment", kept.environment()).await.unwrap(),
        WorkerEnvironment::HUB_MACHINE
    );
    set.shut_down().await;
}

#[tokio::test]
async fn a_stuck_describe_ends_on_shutdown_or_at_its_limit_even_without_a_client() {
    let binary = fs::read(RECORDING).unwrap();
    for shutdown in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let cache = dir.join("providers");
        fs::create_dir(&cache).unwrap();
        let (_server, releases) = Publishing::new().downloaded(&cache, "microsandbox", "0.1.8", &binary).serve();
        let (set, _gate) = published(dir, releases);
        let slow = set.program(&"elsewhere".into()).unwrap().clone();
        let open = tokio::spawn(async move { slow.environment().await });
        let child = describing(&cache).await;

        if shutdown {
            waiting::task::for_signal("provider shutdown", set.shut_down()).await;
        } else {
            pause();
            advance(HELLO_ANSWERED_WITHIN).await;
            resume();
        }

        let result = waiting::task::for_signal("stuck describe to end", open).await.unwrap();
        assert!(matches!(result, Err(providers::ProviderError::Io { .. })), "{result:?}");
        released(&cache, &child).await;
        assert!(!cache.join("microsandbox").exists());
        assert!(!cache.join("microsandbox.new").exists());
    }
}
