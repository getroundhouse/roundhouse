#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::fixtures::{github_account, github_user, observed};
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, Observation, Observed, Rev, SessionStatus};
use test_hub::TestHub;

use crate::settings::open_settings;
use crate::support::{Ui, one_chat};

#[gpui_kit::test]
fn a_github_account_whose_username_isnt_known_is_drawn_by_its_number(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(SessionStatus::Idle, Vec::new());
    let named = github_account("github-0001");
    let mut unnamed = github_account("github-0002");
    unnamed.user = github_user(7);
    hub.github().add_account(&unnamed);
    hub.github().add_account(&named);
    hub.observe(observed::username(named.id.clone(), "ada"));
    let username = Observed::NotKnown;
    hub.observe(Observation::GithubUsername { account: unnamed.id.clone(), username, rev: Rev::default() });
    hub.github().set_default(&named.id);
    let mut ui = Ui::open_on(cx, &hub);

    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("both accounts", |ui| ui.has("git-account-github-0002") && ui.has("git-account-github-0001"));

    let shown = ui.texts_shown();
    assert!(shown.contains("#7"), "{shown}");
    let view = ui.view();
    let records = view.records();
    let order: Vec<String> = records.github_accounts().iter().map(|a| a.id.to_string()).collect();
    assert_eq!(order, ["github-0001", "github-0002"], "the unnamed one after the named");
}

#[gpui_kit::test]
fn the_model_picker_waits_while_discovery_is_running(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agent_offers(crate::support::agent_offers()).build();
    let client = hub.connect("test").unwrap();
    let login =
        client.account_connect(AgentKind::Claude, "Work", protocol::model::LoginToken::new("tok"), None).unwrap();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let key = ModelListKey::Preflight {
        agent: AgentKind::Claude,
        provider: "local".into(),
        account: Some(login.id),
        cli_version: None,
    };
    hub.add_model_list(ModelList { key, lookup: ModelLookup::Asking, rev: Rev::default() }, None);
    let mut ui = Ui::open_on(cx, &hub);

    ui.open_new_workspace();
    ui.click("new-workspace-model");
    ui.click("picker-models");
    ui.pick_item("filter-agents", "Claude Code");

    ui.wait("Loading models…", |ui| ui.texts_shown().contains("Loading models…"));
    assert!(ui.texts_shown().contains("Loading models…"));
    assert!(!ui.has(("model-match", 0usize)), "no Claude models yet");
}
