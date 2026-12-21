use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use github::{Github, GithubConfig};
use protocol::Build;
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::HubStart;
use protocol::client::accounts::{AccountConnect, Choice};
use protocol::client::agent_catalog::{AgentCatalogClient, Choices, DefaultLogin, RefreshOutcome, Resolved};
use protocol::client::machines::ChooseLocalCli;
use protocol::model::{
    AgentDescription, AgentKind, CliSource, CliVersion, LoginToken, ModelListKey, ModelLookup, Observation,
    ProviderName,
};
use protocol::provider::{ClonePersistence, WorkerFilesystem, WorkerMachines};
use providers::{Provider, WorkerEnvironment, WorkerReach};
use test_worker::{ConnectWorker, InMemoryProvider, WorkerRegistry};

use super::super::discovery::PreflightAnswer;
use crate::hub::doubles::in_memory_dial;
use crate::hub::tests::{NO_GITHUB, described, store_of};
use crate::hub::{AgentOffer, Hub, HubDirs};
use crate::incoming::Endpoints;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::store::tests::{open_in, store_with_session};
use crate::timers::Timers;

pub(super) fn catalog(model: &'static str, label: &'static str) -> ModelCatalog {
    ModelCatalog {
        offered: vec![protocol::fixtures::offer(model, label, &[Effort::Low], Effort::Low)],
        default_model: None,
    }
}

pub(super) fn found(model: &'static str, label: &'static str) -> PreflightAnswer {
    PreflightAnswer::Found { catalog: catalog(model, label), account: None }
}

pub(super) fn preflight(provider: &str, cli_version: Option<&str>) -> ModelListKey {
    ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: provider.into(),
        account: None,
        cli_version: cli_version.map(CliVersion::new),
    }
}

pub(super) fn per_workspace_env() -> WorkerEnvironment {
    WorkerEnvironment {
        filesystem: WorkerFilesystem::Separate,
        clones: ClonePersistence::Ephemeral,
        machines: WorkerMachines::PerWorkspace,
    }
}

pub(super) fn discoverable_codex_with(
    managed_version: Option<&str>,
    direct: Option<protocol::model::ModelService>,
) -> AgentOffer {
    let mut description: AgentDescription = described();
    description.kind = AgentKind::Codex;
    description.name = "Codex".into();
    description.managed_version = managed_version.map(str::to_owned);
    AgentOffer::discoverable(description, direct)
}

fn discoverable_codex(managed_version: Option<&str>) -> AgentOffer {
    discoverable_codex_with(managed_version, None)
}

pub(super) fn memory_provider(name: &str, environment: WorkerEnvironment) -> Arc<dyn Provider> {
    let dial = in_memory_dial();
    let connect: ConnectWorker = Arc::new(move |instance_id, stream| dial.arrive(instance_id, stream));
    Arc::new(
        InMemoryProvider::new(name, WorkerReach::Loopback, connect, WorkerRegistry::default())
            .with_environment(environment),
    )
}

pub(super) fn hub_with_offers(
    dir: &Path,
    again: bool,
    agents: Vec<AgentOffer>,
    extra: Vec<Arc<dyn Provider>>,
) -> Arc<Hub> {
    let store = Arc::new(if again { open_in(dir) } else { store_with_session(dir) });
    let local = memory_provider(ProviderName::LOCAL, WorkerEnvironment::HUB_MACHINE);
    let mut names = vec![local.name().to_owned()];
    names.extend(extra.iter().map(|provider| provider.name().to_owned()));
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    store.register_providers(&name_refs).unwrap();
    let extra = extra.into_iter().map(|provider| (provider, Some("microsandbox"))).collect();
    let providers = ProviderSet::from_providers(local, extra);
    let dirs = HubDirs::in_dir(dir);
    let endpoints = Arc::new(Endpoints::in_dir(&dirs.data, Arc::clone(&store)));
    let github = Github::new(GithubConfig::at(NO_GITHUB.to_string()));
    let machine = MachineEnvironment::only(&[]);
    Arc::new(Hub::new(
        Build::UNSTAMPED,
        store,
        dirs,
        &endpoints,
        providers,
        github,
        machine,
        agents,
        HubStart::ByHand,
        &Timers::DEFAULT,
    ))
}

pub(super) fn hub_with_providers(
    dir: &Path,
    again: bool,
    managed_version: Option<&str>,
    extra: Vec<Arc<dyn Provider>>,
) -> Arc<Hub> {
    hub_with_offers(dir, again, vec![discoverable_codex(managed_version)], extra)
}

pub(super) async fn wait_answered(hub: &Hub, key: &ModelListKey) {
    waiting::task::until(Duration::from_secs(5), "model list settled", || {
        hub.model_list_held(key).is_some_and(|list| list.lookup == ModelLookup::Answered)
    })
    .await;
}

#[tokio::test]
async fn managed_ambient_keys_pin_cli_version_and_refresh_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let extra = || vec![memory_provider("shared", WorkerEnvironment::HUB_MACHINE)];
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), extra());
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| Ok(found("m1", "Model 1")))));
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let local_key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    let shared_key = preflight("shared", Some("0.178.0"));
    for key in [&local_key, &shared_key] {
        wait_answered(&hub, key).await;
    }

    // Stale or mismatched cli_version refreshes are rejected.
    for bad in [
        preflight("shared", Some("0.177.0")),
        preflight("shared", None),
        preflight(ProviderName::LOCAL, None),
        preflight(ProviderName::LOCAL, Some("0.177.0")),
    ] {
        assert!(matches!(hub.refresh_model_catalog(bad).await.unwrap(), RefreshOutcome::Unavailable { .. }));
    }

    hub.observations_written().await;
    drop(hub);

    // After restart, local and shared serve saved choices and re-run preflight proactively.
    let again = hub_with_providers(dir.path(), true, Some("0.178.0"), extra());
    let local_calls = Arc::new(AtomicUsize::new(0));
    let shared_calls = Arc::new(AtomicUsize::new(0));
    let (on_local, on_shared) = (Arc::clone(&local_calls), Arc::clone(&shared_calls));
    again.set_preflight_stand_in(Some(Arc::new(move |_, provider, _| {
        match provider.as_str() {
            "local" => on_local.fetch_add(1, Ordering::SeqCst),
            "shared" => on_shared.fetch_add(1, Ordering::SeqCst),
            other => panic!("unexpected provider {other}"),
        };
        Ok(found("m1", "Model 1"))
    })));
    again.publish_providers().await;
    again.reconcile_model_catalogs().await;

    for key in [&local_key, &shared_key] {
        wait_answered(&again, key).await;
    }
    assert_eq!(local_calls.load(Ordering::SeqCst), 1, "local re-asked after restart");
    assert_eq!(shared_calls.load(Ordering::SeqCst), 1, "shared remote re-asked after restart");

    // Switching local to System drops cli_version from the local key while leaving managed remotes versioned.
    again.choose_local_cli(ChooseLocalCli { agent: AgentKind::Codex, source: CliSource::System }).await.unwrap();
    assert_eq!(
        again.preflight_key(AgentKind::Codex, ProviderName::LOCAL.into(), None).await.unwrap(),
        preflight(ProviderName::LOCAL, None)
    );
    assert_eq!(again.preflight_key(AgentKind::Codex, "shared".into(), None).await.unwrap(), shared_key);
}

#[tokio::test]
async fn upgrading_managed_version_forgets_stale_pinned_catalog_and_warms_new_version() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| Ok(found("old-model", "Old Model")))));
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let old_key = preflight(ProviderName::LOCAL, Some("0.178.0"));
    wait_answered(&hub, &old_key).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_with_providers(dir.path(), true, Some("0.179.0"), Vec::new());
    again.set_preflight_stand_in(Some(Arc::new(|_, _, _| Ok(found("new-model", "New Model")))));
    again.publish_providers().await;
    again.reconcile_model_catalogs().await;

    let new_key = preflight(ProviderName::LOCAL, Some("0.179.0"));
    wait_answered(&again, &new_key).await;

    let records = again.records_list().await.unwrap();
    assert!(
        !records.observations.iter().any(|o| matches!(o, Observation::ModelCatalog { list, .. } if *list == old_key))
    );
    assert!(!records.model_lists.iter().any(|list| list.key == old_key));

    let client = AgentCatalogClient::new(again.seven_for_test("phone", tokio::runtime::Handle::current()));
    let snapshot = client.current().snapshot().await.unwrap();
    assert!(snapshot.entry(&old_key).is_none());
    assert_eq!(snapshot.entry(&new_key).unwrap().choices, Choices::Ready(catalog("new-model", "New Model")));
    assert!(matches!(
        snapshot.for_new_chat(AgentKind::Codex, &ProviderName::LOCAL.into()),
        Resolved::Ready { models, .. } if *models == catalog("new-model", "New Model")
    ));

    assert!(matches!(again.refresh_model_catalog(old_key).await.unwrap(), RefreshOutcome::Unavailable { .. }));
    assert_eq!(again.refresh_model_catalog(new_key).await.unwrap(), RefreshOutcome::Started);
}

#[tokio::test]
async fn account_preflight_on_per_workspace_provider_runs_and_schedules_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let hub =
        hub_with_providers(dir.path(), false, Some("0.178.0"), vec![memory_provider("sandbox", per_workspace_env())]);
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| Ok(found("acct-model", "Account Model")))));
    let connect = AccountConnect {
        agent: AgentKind::Codex,
        token: LoginToken::new("synthetic"),
        name: "Work".into(),
        account: None,
    };
    let account = hub.account_connect(connect).await.unwrap();
    assert!(store_of(&hub).account(&account.id).unwrap().is_some());
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let key = ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "sandbox".into(),
        account: Some(account.id),
        cli_version: Some(CliVersion::new("0.178.0")),
    };
    wait_answered(&hub, &key).await;
    assert_eq!(hub.preflight_key(AgentKind::Codex, "sandbox".into(), key.account().cloned()).await.unwrap(), key);
    let desired = std::collections::HashSet::from([key]);
    assert!(
        hub.model_lists.next_due_at(&hub.observations, &desired).is_some(),
        "account preflight refreshes on schedule"
    );
}

#[tokio::test]
async fn changing_default_or_connecting_an_account_keeps_other_and_ambient_catalogs() {
    let dir = tempfile::tempdir().unwrap();
    let hub =
        hub_with_providers(dir.path(), false, Some("0.178.0"), vec![memory_provider("sandbox", per_workspace_env())]);
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| Ok(found("m1", "Model 1")))));
    hub.publish_providers().await;
    hub.reconcile_model_catalogs().await;

    let ambient = preflight(ProviderName::LOCAL, Some("0.178.0"));
    wait_answered(&hub, &ambient).await;

    let connect = |name: &str, token: &str, account| AccountConnect {
        agent: AgentKind::Codex,
        token: LoginToken::new(token),
        name: name.into(),
        account,
    };
    let first = hub.account_connect(connect("Work", "tok-1", None)).await.unwrap();
    let second = hub.account_connect(connect("Personal", "tok-2", None)).await.unwrap();
    let first_key = ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "sandbox".into(),
        account: Some(first.id.clone()),
        cli_version: Some(CliVersion::new("0.178.0")),
    };
    let second_key = ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "sandbox".into(),
        account: Some(second.id.clone()),
        cli_version: Some(CliVersion::new("0.178.0")),
    };
    hub.reconcile_model_catalogs().await;
    wait_answered(&hub, &first_key).await;
    wait_answered(&hub, &second_key).await;

    // Switching default and toggling automatic keep ambient and both account catalogs intact while updating defaults.
    hub.select_for_test(AgentKind::Codex, Choice::Account(second.id.clone())).await;
    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let snapshot = client.current().snapshot().await.unwrap();
    assert_eq!(snapshot.default_login(AgentKind::Codex), Some(&DefaultLogin::Account(second.id.clone())));
    for kept in [&ambient, &first_key, &second_key] {
        assert!(hub.model_list_held(kept).is_some(), "kept across set_default: {kept}");
    }

    hub.select_for_test(AgentKind::Codex, Choice::Automatic).await;
    for kept in [&ambient, &first_key, &second_key] {
        assert!(hub.model_list_held(kept).is_some(), "kept across set_automatic: {kept}");
    }

    // Reconnecting an existing account drops only that account's list, leaving others and ambient untouched.
    hub.account_connect(connect("Work", "tok-1-new", Some(first.id))).await.unwrap();
    assert!(hub.model_list_held(&first_key).is_none(), "reconnected account's list cleared");
    assert!(hub.model_list_held(&second_key).is_some(), "other account's list kept");
    assert!(hub.model_list_held(&ambient).is_some(), "ambient list kept");
}

fn all_three_discoverable_offers() -> Vec<AgentOffer> {
    use protocol::model::{AgentSignIn, LoginDescription};

    let offer = |kind, name: &str, login, sign_in| {
        let mut desc = described();
        desc.kind = kind;
        desc.name = name.into();
        desc.managed_version = Some("1.0.0".into());
        desc.login = login;
        desc.sign_in = sign_in;
        AgentOffer::discoverable(desc, None)
    };
    let token_login = Some(LoginDescription { made_with: "claude setup-token".into(), lasts_ms: None });
    vec![
        offer(AgentKind::Claude, "Claude", token_login, None),
        offer(AgentKind::Codex, "Codex", None, Some(AgentSignIn::ChatGpt)),
        offer(AgentKind::Antigravity, "Antigravity", None, None),
    ]
}

#[tokio::test]
async fn every_agent_skips_ambient_preflight_on_blank_per_workspace_sandboxes() {
    let dir = tempfile::tempdir().unwrap();
    let offers = all_three_discoverable_offers();
    let extra = vec![
        memory_provider("sandbox", per_workspace_env()),
        memory_provider("shared", WorkerEnvironment::HUB_MACHINE),
    ];
    let hub = hub_with_offers(dir.path(), false, offers, extra);
    let sandbox_calls = Arc::new(AtomicUsize::new(0));
    let seen_sandbox = Arc::clone(&sandbox_calls);
    hub.set_preflight_stand_in(Some(Arc::new(move |_, provider, _| {
        if provider.as_str() == "sandbox" {
            seen_sandbox.fetch_add(1, Ordering::SeqCst);
        }
        Ok(found("m1", "Model 1"))
    })));
    hub.publish_providers().await;
    let watcher = tokio::spawn(Arc::clone(&hub).watch_model_catalogs());

    for agent in [AgentKind::Claude, AgentKind::Codex, AgentKind::Antigravity] {
        let key = |provider: &str| ModelListKey::Preflight {
            agent,
            provider: provider.into(),
            account: None,
            cli_version: Some(CliVersion::new("1.0.0")),
        };
        wait_answered(&hub, &key(ProviderName::LOCAL)).await;
        wait_answered(&hub, &key("shared")).await;

        assert!(matches!(hub.refresh_model_catalog(key("sandbox")).await.unwrap(), RefreshOutcome::Unavailable { .. }));
        assert!(
            hub.agent_for(
                agent,
                crate::hub::ModelContext::Project { project: "alder".into(), provider: Some("sandbox".into()) }
            )
            .await
            .is_err()
        );
        assert!(hub.model_list_held(&key("sandbox")).is_none(), "{agent:?}");
    }
    watcher.abort();
    assert_eq!(sandbox_calls.load(Ordering::SeqCst), 0, "blank per-workspace sandbox never ran ambient preflight");

    let client = AgentCatalogClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let snapshot = client.current().snapshot().await.unwrap();
    for (agent, expected_phrase) in [
        (AgentKind::Claude, "connected account"),
        (AgentKind::Codex, "connected account"),
        (AgentKind::Antigravity, "login on the machine"),
    ] {
        assert!(matches!(snapshot.for_new_chat(agent, &ProviderName::LOCAL.into()), Resolved::Ready { .. }));
        assert!(matches!(snapshot.for_new_chat(agent, &"shared".into()), Resolved::Ready { .. }));
        assert!(
            matches!(snapshot.for_new_chat(agent, &"sandbox".into()), Resolved::Unavailable { reason, .. } if reason.contains(expected_phrase)),
            "expected {agent:?} on sandbox to explain '{expected_phrase}'"
        );
    }
}
