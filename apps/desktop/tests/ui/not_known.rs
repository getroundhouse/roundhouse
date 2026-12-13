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
fn the_model_picker_waits_for_a_list_a_lookup_answered(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let key = ModelListKey::Preflight {
        repository: hub.workspace_record(&workspace).repository_id,
        agent: AgentKind::Codex,
        project,
        provider: "local".into(),
        account: None,
        cli_version: None,
    };
    hub.add_model_list(ModelList { key, lookup: ModelLookup::Answered, rev: Rev::default() }, None);
    let mut ui = Ui::open_on(cx, &hub);

    ui.open_new_workspace();
    ui.pick_item("new-workspace-agent", "Codex");

    ui.wait("Loading models…", |ui| ui.has("load-models"));
    assert!(ui.texts_shown().contains("Loading models…"));
    assert!(!ui.has("new-workspace-model"), "nothing to pick from");
}
