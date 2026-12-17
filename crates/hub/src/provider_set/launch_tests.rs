use std::sync::Arc;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::model::ProviderStatus;
use providers::{Provider, WorkerEnvironment};
use tokio::time::timeout;

use super::tests::{assert_one_launch, recording_args, recording_within};
use crate::hub::tests::hub_with_provider;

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
        std::fs::create_dir(&dir).unwrap();
        let mut args = recording_args(&dir);
        args.retain(|arg| arg != "--provider-two");
        if let Some(option) = option {
            args.push(option.into());
        }
        let set = recording_within(&dir, &args, Duration::from_millis(500));
        let child = set.program(&"elsewhere".into()).unwrap();
        let hub = Arc::new(hub_with_provider(root.path(), child.clone()));
        let test = ChangeProvider { name: "elsewhere".into(), expected: None, change: ProviderChange::Test };

        let result = timeout(Duration::from_secs(2), hub.change_provider(test)).await.unwrap();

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

    use super::tests::{RECORDING, load};
    use crate::provider_link::Protocol;
    use crate::published_providers::PublishedProviders;
    use crate::published_providers::tests::{install_two, nowhere};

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
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), "describe\n");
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
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), "describe\nserve\n");
    set.shut_down().await;

    let wrong = "#!/bin/sh\necho \"$@\" >> \"$0.calls\"\nprintf 'wrong profile'\nread -r input\n";
    process::testing::write_program(&executable, wrong).unwrap();
    let set = load(dir, &dir.join("providers.json"), &providers, Protocol::Two).edited(&add).unwrap();
    let child = set.program(&add.name).unwrap();
    let Err(ProviderError::Io { source, .. }) = child.environment().await else { panic!() };
    assert_eq!(source.get_ref().unwrap().downcast_ref::<rrpc::Error>(), Some(&rrpc::Error::Incompatible));
    assert_eq!(child.state().borrow().status, ProviderStatus::Failed);
    assert!(child.state().borrow().declared.is_none());
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), "describe\nserve\nserve\n");
    set.shut_down().await;
}
