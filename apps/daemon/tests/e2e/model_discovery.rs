use protocol::capability::settings::{Effort, Settings};
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::model::{AgentKind, ModelListKey, ModelLookup, ModelName, NewWorkspaceDraftToKeep, Observation};
use serde_json::{Value, json};

use crate::support::{TestDaemon, git, known, wait_until};

#[test]
fn a_fresh_hub_discovers_the_model_and_effort_it_sends_on_the_first_turn() {
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_CODEX_BIN, program)]);
    daemon.make_through_a_provider();
    let client = daemon.client();
    let repo = client.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let model = ModelName::named("model-from-this-login");
    offer_models(&daemon, &model);

    let asked = ModelsFor { agent: AgentKind::Codex, target: ModelTarget::Project(repo.id.clone()), again: false };
    let first = client.models_for(asked.clone()).unwrap();
    let catalog = answered(&daemon, &first.key, 1);
    assert!(client.workspace_list(true).unwrap().is_empty());
    let launch: protocol::provider::OpenPreflight =
        serde_json::from_slice(&std::fs::read(daemon.path("instances-made.preflight")).unwrap()).unwrap();
    assert_eq!(launch.project, repo.origin);
    assert_eq!(launch.agent, AgentKind::Codex);
    assert!(daemon.instances_made().is_empty());
    let (effort, no_effort) = as_offered(&catalog, &model);
    assert!(requests(&daemon).iter().all(|v| v["method"] != "thread/start" && v["method"] != "turn/start"));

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
    assert!(client.workspace_list(true).unwrap().is_empty());
    assert_eq!(client.records().unwrap().new_workspace_draft.unwrap().text, obsolete.text);
    let made = client.new_workspace_create(&draft, "discovery".into()).unwrap();
    assert_eq!(made.workspace.provider.as_str(), "recording");
    assert_eq!(made.unchosen, None);
    assert_eq!(made.unsent, None);
    saw_first_turn(&made.workspace, &model);
    let chat = client.models_for(ModelsFor { target: ModelTarget::Session(made.session.id.clone()), ..asked.clone() });
    assert_eq!(chat.unwrap().key, first.key, "the chat's list is the dialog's");
    assert_eq!(lists_asked(&daemon), 1, "the dialog's list served the checks and the first chat");
    let obsolete = Settings { model: obsolete.model, ..Settings::default() };
    assert!(
        client.session_configure(&made.session.id, obsolete).is_err(),
        "a model no longer offered, from any client"
    );
    let change = |effort| Settings { model: Some(no_effort.clone()), effort: Some(effort), ..Settings::default() };
    assert!(client.session_configure(&made.session.id, change(Effort::None)).is_err());
    assert_eq!(client.session_get(&made.session.id).unwrap().model, model);
    let cleared = client.session_configure(&made.session.id, change(Effort::Unset)).unwrap();
    assert_eq!(cleared.model, no_effort);
    assert_eq!(cleared.effort, Effort::Unset);

    client.models_for(ModelsFor { again: true, ..asked }).unwrap();
    answered(&daemon, &first.key, 2);
}

/// The default effort of `model`, which the catalog offers first, at its efforts, and the model after it, which has
/// none.
fn as_offered(catalog: &protocol::capability::settings::ModelCatalog, model: &ModelName) -> (Effort, ModelName) {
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

fn answered(daemon: &TestDaemon, key: &ModelListKey, times: usize) -> protocol::capability::settings::ModelCatalog {
    let client = daemon.client();
    let mut catalog = None;
    wait_until("the agent's answer", || {
        let records = client.records().unwrap();
        let answered = records.model_lists.iter().any(|list| list.key == *key && list.lookup == ModelLookup::Answered);
        catalog = records.observations.iter().find_map(|observation| match observation {
            Observation::ModelCatalog { list, catalog, .. } if list == key => known(catalog).cloned(),
            _ => None,
        });
        answered && catalog.is_some() && lists_asked(daemon) == times
    });
    catalog.unwrap()
}

fn requests(daemon: &TestDaemon) -> Vec<Value> {
    let asked = std::fs::read_to_string(daemon.repo().join("native-requests.jsonl")).unwrap_or_default();
    asked.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

fn lists_asked(daemon: &TestDaemon) -> usize {
    requests(daemon).iter().filter(|v| v["method"] == "model/list" && v["params"]["cursor"].is_null()).count()
}

pub(super) fn offer_models(daemon: &TestDaemon, model: &ModelName) {
    offer_in(&daemon.repo(), model);
}

fn offer_in(repo: &std::path::Path, model: &ModelName) {
    let other = json!({"model":"without-effort","displayName":"No effort control","isDefault":false,"hidden":false,"supportedReasoningEfforts":[]});
    let native = json!({"model":model,"displayName":"Discovery model","isDefault":true,"hidden":false,
        "supportedReasoningEfforts":[{"reasoningEffort":"none"},{"reasoningEffort":"deliberate","displayName":"Take time"}],"defaultReasoningEffort":"deliberate"});
    let script = json!([
        {"on":"model/list","params":{"cursor":null,"includeHidden":false},"actions":[{"result":{"data":[native],"nextCursor":"page-two"}}]},
        {"on":"model/list","params":{"cursor":"page-two","includeHidden":false},"actions":[{"result":{"data":[other],"nextCursor":null}}]},
        {"on":"turn/start","actions":[{"result":{"turn":{"id":"turn"}}}]}
    ]);
    std::fs::write(repo.join("native-script.json"), script.to_string()).unwrap();
    git(repo, &["add", "native-script.json"]);
    git(repo, &["commit", "-qm", "the project's model source"]);
}

pub(super) fn saw_first_turn(workspace: &protocol::model::Workspace, model: &ModelName) {
    let requests = std::path::Path::new(workspace.path.as_ref().unwrap()).join("native-requests.jsonl");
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

/// The project has no catalog for the stand-in to give, so it exits without an answer, until one is committed.
#[test]
fn a_model_list_that_failed_is_answered_once_asked_again_after_the_agent_can_answer() {
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_CODEX_BIN, program)]);
    daemon.make_through_a_provider();
    let client = daemon.client();
    let repo = client.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let asked = ModelsFor { agent: AgentKind::Codex, target: ModelTarget::Project(repo.id), again: false };
    let first = client.models_for(asked.clone()).unwrap();
    let lookup = || {
        let lists = client.records().unwrap().model_lists;
        lists.into_iter().find(|list| list.key == first.key).map(|list| list.lookup)
    };
    wait_until("the lookup to fail", || matches!(lookup(), Some(ModelLookup::Failed { .. })));
    let model = ModelName::named("model-from-this-login");
    offer_models(&daemon, &model);

    let again = client.models_for(ModelsFor { again: true, ..asked }).unwrap();

    assert_eq!(again.key, first.key);
    let catalog = answered(&daemon, &first.key, 1);
    assert_eq!(catalog.default_model, Some(model));
}

#[test]
fn before_any_workspace_each_repository_answers_for_the_models_its_checkout_offers() {
    use protocol::client::records::{AddTo, ProjectAdd, ProjectList, RepositoryChoice};
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let daemon = TestDaemon::start_with(vec![(agents::ENV_CODEX_BIN, program)]);
    let client = daemon.client();
    let api = daemon.path("api");
    process::testing::repository_with_a_commit(&api);
    let web = ModelName::named("web-model");
    let backend = ModelName::named("api-model");
    offer_in(&daemon.repo(), &web);
    offer_in(&api, &backend);
    let plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: [daemon.repo(), api]
            .map(|p| RepositoryChoice::Folder { path: p.to_string_lossy().into_owned() })
            .to_vec(),
        clones: None,
    };
    let project = client.call(plan).unwrap().added.unwrap();
    let listed = client.call(ProjectList).unwrap();
    assert_eq!(listed.repositories.len(), 2);
    for repo in &listed.repositories {
        let target = ModelTarget::Repository { project: project.clone(), repository: repo.id.clone() };
        let list = client.models_for(ModelsFor { agent: AgentKind::Codex, target, again: false }).unwrap();
        assert!(matches!(&list.key, ModelListKey::Preflight { repository: Some(id), .. } if id == &repo.id));
        let expected = if repo.name == "api" { &backend } else { &web };
        wait_until("the selected repository's own model", || {
            client.records().unwrap().observations.iter().any(|observation| match observation {
                Observation::ModelCatalog { list: key, catalog, .. } if key == &list.key => {
                    known(catalog).and_then(|catalog| catalog.default_model.as_ref()) == Some(expected)
                }
                _ => false,
            })
        });
    }
    assert!(client.workspace_list(true).unwrap().is_empty());
}
