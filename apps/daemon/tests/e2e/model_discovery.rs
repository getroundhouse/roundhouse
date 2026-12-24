use std::path::Path;

use agents_managed::AgentClis;
use protocol::capability::settings::{Effort, ModelCatalog, Settings};
use protocol::client::agent_catalog::{AgentCatalogClient, Choices, RefreshOutcome};
use protocol::dialing::{WorkerProtocol, WorkerTicket};
use protocol::model::{AgentKind, CliVersion, ModelListKey, ModelName, NewWorkspaceDraftToKeep, ProviderName};
use serde_json::{Value, json};

use crate::support::{TestDaemon, git, wait_until};

fn codex_daemon(proactive: bool) -> TestDaemon {
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_CODEX_BIN, program)]);
    let script_dir = daemon.path("preflight-standin");
    std::fs::create_dir_all(&script_dir).unwrap();
    daemon.env.set("NATIVE_STANDIN_DIR", script_dir.to_string_lossy().as_ref());
    if proactive {
        let (var, val) = hub::Watchers { model_catalog: true, ..hub::Watchers::NONE }.env();
        daemon.env.set(var, &val);
    }
    daemon
}

fn refresh(client: &client_core::Connection, key: ModelListKey) -> RefreshOutcome {
    client.send(|api: AgentCatalogClient| api.refresh(key)).wait().unwrap()
}

fn preflight_dir(daemon: &TestDaemon) -> std::path::PathBuf {
    daemon.path("preflight-standin")
}

fn preflight_key(provider: &str, cli_version: Option<CliVersion>) -> ModelListKey {
    ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: ProviderName::from(provider),
        account: None,
        cli_version,
    }
}

fn managed_version(agent: AgentKind) -> CliVersion {
    CliVersion::new(AgentClis::managed_version(agent).expect("agent has a managed CLI version"))
}

fn claude_preflight_key(provider: &str) -> ModelListKey {
    ModelListKey::Preflight {
        agent: AgentKind::Claude,
        provider: ProviderName::from(provider),
        account: None,
        cli_version: Some(managed_version(AgentKind::Claude)),
    }
}

fn wait_ready(
    watch: &client_core::ListWatch<protocol::client::agent_catalog::Catalog>,
    key: &ModelListKey,
) -> ModelCatalog {
    let mut found = None;
    wait_until("catalog entry ready", || {
        if let Ok(Some(published)) = watch.current()
            && let Some(entry) = published.value.entry(key)
            && let Choices::Ready(catalog) = &entry.choices
        {
            found = Some(catalog.clone());
            return true;
        }
        false
    });
    found.unwrap()
}

fn live_provider_instances(daemon: &TestDaemon) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(daemon.path("provider-instances")) else { return Vec::new() };
    entries.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

fn script_json(model: &ModelName) -> String {
    let other = json!({"model":"without-effort","displayName":"No effort control","isDefault":false,"hidden":false,"supportedReasoningEfforts":[]});
    let native = json!({"model":model,"displayName":"Discovery model","isDefault":true,"hidden":false,
        "supportedReasoningEfforts":[{"reasoningEffort":"none"},{"reasoningEffort":"deliberate","displayName":"Take time"}],"defaultReasoningEffort":"deliberate"});
    json!([
        {"on":"model/list","params":{"cursor":null,"includeHidden":false},"actions":[{"result":{"data":[native],"nextCursor":"page-two"}}]},
        {"on":"model/list","params":{"cursor":"page-two","includeHidden":false},"actions":[{"result":{"data":[other],"nextCursor":null}}]},
        {"on":"turn/start","actions":[
            {"result":{"turn":{"id":"turn"}}},
            {"method":"turn/started","params":{"threadId":"thread","turn":{"id":"turn","status":"inProgress"}}},
            {"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"type":"userMessage"}}},
            {"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"completed"}}}
        ]}
    ])
    .to_string()
}

pub(super) fn offer_models(daemon: &TestDaemon, model: &ModelName) {
    let script = script_json(model);
    std::fs::write(daemon.repo().join("native-script.json"), &script).unwrap();
    git(&daemon.repo(), &["add", "native-script.json"]);
    git(&daemon.repo(), &["commit", "-qm", "the project's model source"]);
    if preflight_dir(daemon).is_dir() {
        std::fs::write(preflight_dir(daemon).join("native-script.json"), &script).unwrap();
    }
}

fn preflight_requests(daemon: &TestDaemon) -> Vec<Value> {
    let asked = std::fs::read_to_string(preflight_dir(daemon).join("native-requests.jsonl")).unwrap_or_default();
    asked.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

fn lists_asked(daemon: &TestDaemon) -> usize {
    preflight_requests(daemon).iter().filter(|v| v["method"] == "model/list" && v["params"]["cursor"].is_null()).count()
}

fn as_offered(catalog: &ModelCatalog, model: &ModelName) -> (Effort, ModelName) {
    let [offer, no_effort] = catalog.offered.as_slice() else { panic!("unexpected catalog: {catalog:?}") };
    assert_eq!(catalog.default_model.as_ref(), Some(model));
    assert_eq!(offer.model, *model);
    assert_eq!(offer.efforts[0].id().as_str(), Some("none"));
    assert_eq!(offer.efforts[1].label(), Some("Take time"));
    assert!(no_effort.efforts.is_empty());
    let effort = offer.default_effort.clone().unwrap();
    assert_eq!(effort.as_str(), Some("deliberate"));
    (effort, no_effort.model.clone())
}

pub(super) fn saw_first_turn(workspace: &protocol::model::Workspace, model: &ModelName) {
    let requests = Path::new(workspace.path.as_ref().unwrap()).join("native-requests.jsonl");
    wait_until("first turn with the selected model and effort", || {
        std::fs::read_to_string(&requests)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|v| {
                v["method"] == "turn/start"
                    && v["params"]["model"] == model.as_str()
                    && v["params"]["effort"] == "deliberate"
            })
    });
}

#[test]
fn a_fresh_hub_proactively_discovers_models_on_ephemeral_worker_seven_before_any_project() {
    let mut daemon = codex_daemon(true);
    let model = ModelName::named("model-from-this-login");
    offer_models(&daemon, &model);
    daemon.make_through_a_provider();

    let on_hub = daemon.hub();
    let watch = client_core::ListWatch::new(on_hub.hub().client::<AgentCatalogClient>().current());
    let key = preflight_key("recording", Some(managed_version(AgentKind::Codex)));
    let local_key = preflight_key("local", Some(managed_version(AgentKind::Codex)));
    let catalog = wait_ready(&watch, &key);
    let _local = wait_ready(&watch, &local_key);
    let claude_catalog = wait_ready(&watch, &claude_preflight_key("recording"));
    let _claude_local = wait_ready(&watch, &claude_preflight_key("local"));
    assert_eq!(claude_catalog.default_model, Some(ModelName::named("opus")));
    let (effort, no_effort) = as_offered(&catalog, &model);

    // Proactively discovered before any project or workspace exists, over Worker 7, with ephemeral instance torn down.
    let client = daemon.client();
    assert!(client.records().unwrap().workspaces.is_empty());
    wait_until("ephemeral preflight instance destroyed", || live_provider_instances(&daemon).is_empty());
    let tickets = daemon.tickets_given();
    assert!(!tickets.is_empty(), "provider must have started an ephemeral worker with a ticket");
    assert!(
        tickets.iter().any(|(_, raw)| WorkerTicket::from(raw.clone()).read().unwrap().protocol == WorkerProtocol::V7)
    );
    let before_workspace = lists_asked(&daemon);
    assert_eq!(before_workspace, 2, "proactive discovery ran once on local and once on recording");

    assert!(preflight_requests(&daemon).iter().all(|v| v["method"] != "thread/start" && v["method"] != "turn/start"));

    verify_workspace_and_chat_validation(&daemon, &client, &key, &model, (effort, &no_effort), before_workspace);
}

fn verify_workspace_and_chat_validation(
    daemon: &TestDaemon,
    client: &client_core::Connection,
    key: &ModelListKey,
    model: &ModelName,
    (effort, no_effort): (Effort, &ModelName),
    before_workspace: usize,
) {
    let repo = test_hub::add_checkout(client, &daemon.repo());
    let draft = NewWorkspaceDraftToKeep {
        agent: Some(AgentKind::Codex),
        project_id: Some(repo.id),
        model: Some(model.clone()),
        effort: Some(effort),
        text: "read the project".into(),
        ..Default::default()
    };
    let mut obsolete = draft.clone();
    obsolete.model = Some(ModelName::named("removed-from-the-account"));
    client.new_workspace_draft_keep(&obsolete).unwrap();
    assert!(client.new_workspace_create(&obsolete, "obsolete".into()).is_err());
    assert!(client.records().unwrap().workspaces.is_empty());

    let made = client.new_workspace_create(&draft, "discovery".into()).unwrap();
    assert_eq!(made.workspace.provider.as_str(), "recording");
    assert_eq!((made.unchosen, made.unsent), (None, None));
    saw_first_turn(&made.workspace, model);
    assert_eq!(
        lists_asked(daemon),
        before_workspace,
        "proactive catalog served creation and first chat without re-running preflight"
    );

    // The CLI writes turn/start before the hub receives its acknowledgement. Configuration must
    // not change the model of a prompt still on its way to the worker.
    wait_until("the first prompt to be taken", || {
        test_hub::listed_session(client, &made.session.id).untaken.is_some_and(|pending| pending.is_empty())
    });
    let bad = Settings { model: obsolete.model, ..Settings::default() };
    assert!(client.session_configure(&made.session.id, bad).is_err());
    let change = |e| Settings { model: Some(no_effort.clone()), effort: Some(e), ..Settings::default() };
    assert!(client.session_configure(&made.session.id, change(Effort::None)).is_err());
    let cleared = client.session_configure(&made.session.id, change(Effort::Unset)).unwrap();
    assert_eq!((cleared.model, cleared.effort), (no_effort.clone(), Effort::Unset));

    // Explicit refresh runs preflight a second time and cleans up the second ephemeral instance too.
    assert_eq!(refresh(client, key.clone()), RefreshOutcome::Started);
    wait_until("explicit preflight refresh completed", || lists_asked(daemon) == before_workspace + 1);
    wait_until("refreshed ephemeral instance destroyed", || live_provider_instances(daemon).len() == 1);
}

#[test]
fn failed_proactive_discovery_recovers_on_explicit_refresh_and_cleans_up_ephemeral_instances() {
    let mut daemon = codex_daemon(true);
    // No native-script.json in preflight-standin yet, so the stand-in fails on startup.
    daemon.make_through_a_provider();

    let on_hub = daemon.hub();
    let watch = client_core::ListWatch::new(on_hub.hub().client::<AgentCatalogClient>().current());
    let key = preflight_key("recording", Some(managed_version(AgentKind::Codex)));
    let _claude = wait_ready(&watch, &claude_preflight_key("recording"));
    wait_until("proactive discovery fails", || {
        watch.current().ok().flatten().is_some_and(|published| {
            matches!(published.value.entry(&key).map(|e| &e.choices), Some(Choices::Failed { previous: None, .. }))
        })
    });
    wait_until("failed ephemeral instance destroyed", || live_provider_instances(&daemon).is_empty());

    let client = daemon.client();
    for bad in [preflight_key("recording", Some(CliVersion::new("0.0.0-stale"))), preflight_key("recording", None)] {
        assert!(matches!(refresh(&client, bad), RefreshOutcome::Unavailable { .. }));
    }

    let model = ModelName::named("recovered-model");
    offer_models(&daemon, &model);
    assert_eq!(refresh(&client, key.clone()), RefreshOutcome::Started);
    let catalog = wait_ready(&watch, &key);
    assert_eq!(catalog.default_model.as_ref(), Some(&model));
    wait_until("recovered ephemeral instance destroyed", || live_provider_instances(&daemon).is_empty());

    drop(watch);
    drop(on_hub);
    daemon.stop_hub();
    daemon.start_hub();

    let restarted = daemon.hub();
    let watch = client_core::ListWatch::new(restarted.hub().client::<AgentCatalogClient>().current());
    let cached = wait_ready(&watch, &key);
    assert_eq!(cached.default_model, Some(model));
    wait_until("post-restart ephemeral instances destroyed", || live_provider_instances(&daemon).is_empty());
}

#[test]
fn per_workspace_provider_skips_ambient_preflight_without_booting_instances() {
    let mut daemon = codex_daemon(true);
    let model = ModelName::named("local-only-model");
    offer_models(&daemon, &model);
    daemon.make_through_ephemeral_provider();

    let on_hub = daemon.hub();
    let watch = client_core::ListWatch::new(on_hub.hub().client::<AgentCatalogClient>().current());
    let local_codex = preflight_key("local", Some(managed_version(AgentKind::Codex)));
    let _local = wait_ready(&watch, &local_codex);
    let _claude_local = wait_ready(&watch, &claude_preflight_key("local"));

    let recording_codex = preflight_key("recording", Some(managed_version(AgentKind::Codex)));
    let recording_claude = claude_preflight_key("recording");
    wait_until("per-workspace provider reports ambient preflight unavailable", || {
        watch.current().ok().flatten().is_some_and(|published| {
            matches!(
                published.value.entry(&recording_codex).map(|e| &e.choices),
                Some(Choices::Unavailable { reason }) if reason.contains("needs a connected account")
            ) && matches!(
                published.value.entry(&recording_claude).map(|e| &e.choices),
                Some(Choices::Unavailable { reason }) if reason.contains("needs a connected account")
            )
        })
    });
    assert!(
        daemon.instances_made().is_empty(),
        "per-workspace provider should not boot ephemeral instances for ambient preflight"
    );
}

#[test]
fn shutting_down_during_in_flight_preflight_destroys_the_ephemeral_instance() {
    // Ask just the recording provider so a local Codex can't signal that the provider's worker is ready.
    let mut daemon = codex_daemon(false);
    let unanswered = json!([{"on":"model/list","actions":[]}]);
    std::fs::write(preflight_dir(&daemon).join("native-script.json"), unanswered.to_string()).unwrap();
    daemon.make_through_a_provider();

    let client = daemon.client();
    let key = preflight_key("recording", Some(managed_version(AgentKind::Codex)));
    assert_eq!(refresh(&client, key), RefreshOutcome::Started);
    wait_until("the provider's Codex received model/list", || lists_asked(&daemon) == 1);
    assert_eq!(live_provider_instances(&daemon).len(), 1);

    client.hub_shutdown().unwrap();
    wait_until("ephemeral instance destroyed on shutdown", || live_provider_instances(&daemon).is_empty());
}
