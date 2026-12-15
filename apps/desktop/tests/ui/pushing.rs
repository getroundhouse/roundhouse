#![cfg(test)]

use desktop::workspace_pane::{INSTALL_APP, OPEN_GIT};
use gpui_kit::TestAppContext;
use protocol::fixtures::observed;
use protocol::model::{GithubRepositoryName, InstalledApp, Reach, SessionStatus};
use test_hub::TestHub;

use crate::support::Ui;

#[gpui_kit::test]
fn a_workspace_on_this_machine_says_nothing_of_whether_the_default_can_push(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("cli");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repository = GithubRepositoryName::named("cli/cli");
    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let reach = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    hub.observe(observed::reach(repo.as_str(), reach));
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the refusal checked", |ui| {
        matches!(ui.view().records().github_reach(&repo), Some(Reach::Refused { .. })) && ui.pane().is_some()
    });
    ui.redraw();

    assert!(!ui.has(OPEN_GIT), "no line on this machine");
}

#[gpui_kit::test]
fn a_workspace_says_why_agents_cant_push_and_its_line_opens_git(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("cli");
    let workspace = hub.workspace(&project, "ledger");
    hub.observe(observed::managed_provider("remote"));
    hub.update_workspace(&workspace, |w| w.provider = "remote".into());
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repository = GithubRepositoryName::named("cli/cli");
    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let reach = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    hub.observe(observed::reach(repo.as_str(), reach));
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the line saying so", |ui| ui.has(OPEN_GIT));
    let installs = ui.has(INSTALL_APP);
    ui.click(OPEN_GIT);

    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    assert!(ui.has("settings-back"), "in Settings, with the way back");
    assert!(!installs, "a token's line has no way to an app's page");
}

#[gpui_kit::test]
fn an_installations_line_opens_where_its_app_is_installed(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("app");
    let workspace = hub.workspace(&project, "ledger");
    hub.observe(observed::managed_provider("remote"));
    hub.update_workspace(&workspace, |w| w.provider = "remote".into());
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let bot = "ada-roundhouse[bot]";
    let installation = Some(InstalledApp { slug: "ada-roundhouse".into(), on: "adalabs".into() });
    let reason = format!("Permission to adalabs/app.git denied to {bot}.");
    let repository = GithubRepositoryName::named("adalabs/app");
    let reach = Reach::Refused { repository, username: bot.into(), reason, installation };
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    hub.observe(observed::reach(repo.as_str(), reach));
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the line saying so", |ui| ui.has(INSTALL_APP));
    ui.click(INSTALL_APP);

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/apps/ada-roundhouse/installations/new"));
    assert!(ui.has(OPEN_GIT), "and Git in Settings beside it");
}
