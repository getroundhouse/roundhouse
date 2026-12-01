//! What a workspace says when agents can't push to its repository on GitHub as the default GitHub account: nothing on
//! a provider that leaves GitHub to its machines, and a line on a provider where Roundhouse sets up GitHub.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::workspace_pane::{INSTALL_APP, OPEN_GIT};
use gpui_kit::TestAppContext;
use protocol::fixtures::observed;
use protocol::model::{GithubRepositoryName, GithubSettings, InstalledApp, ProviderName, Reach, SessionStatus};

use crate::support::open_on_the_world;

/// GitHub refused `ada` on `cli/cli`, but a workspace on the local provider says nothing of it when the hub's settings
/// leave GitHub on this machine to the machine.
#[gpui_kit::test]
fn a_workspace_on_this_machine_says_nothing_of_whether_the_default_can_push(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("cli");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.github = Some(GithubSettings {
        account: None,
        sent: None,
        left_to_machine: vec![ProviderName::from(ProviderName::LOCAL)],
        set_up: Vec::new(),
    });
    let repository = GithubRepositoryName::named("cli/cli");
    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let reach = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    world.observe(observed::reach(repo.clone(), reach));
    let (_fake, mut ui) = open_on_the_world(cx, world);

    ui.wait("the refusal checked", |ui| {
        matches!(ui.view().records().github_reach(&repo), Some(Reach::Refused { .. })) && ui.pane().is_some()
    });
    ui.redraw();

    assert!(!ui.has(OPEN_GIT), "no line on this machine");
}

/// A token's refusal, on a provider where Roundhouse sets up GitHub, which a fake hub's workspace is on, since its
/// settings name no provider left to its machine: the line, and from its button to where it says what to do.
#[gpui_kit::test]
fn a_workspace_says_why_agents_cant_push_and_its_line_opens_git(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("cli");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repository = GithubRepositoryName::named("cli/cli");
    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let reach = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    world.observe(observed::reach(repo, reach));
    let (_fake, mut ui) = open_on_the_world(cx, world);

    ui.wait("the line saying so", |ui| ui.has(OPEN_GIT));
    let installs = ui.has(INSTALL_APP);
    ui.click(OPEN_GIT);

    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    assert!(ui.has("settings-back"), "in Settings, with the way back");
    assert!(!installs, "a token's line has no way to an app's page");
}

/// An app of your own's installation on adalabs, the default, refused `adalabs/app`, which the person didn't give it
/// there, so the line has a way to GitHub's page for installing the app, where they do that. Which installation the
/// hub finds, and what it says of it, is the hub's own tests', `github_reach`'s among them, so this opens on a fake hub
/// that says it.
#[gpui_kit::test]
fn an_installations_line_opens_where_its_app_is_installed(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("app");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let bot = "ada-roundhouse[bot]";
    let installation = Some(InstalledApp { slug: "ada-roundhouse".into(), on: "adalabs".into() });
    let reason = format!("Permission to adalabs/app.git denied to {bot}.");
    let repository = GithubRepositoryName::named("adalabs/app");
    let reach = Reach::Refused { repository, username: bot.into(), reason, installation };
    world.observe(observed::reach(repo, reach));
    let (_fake, mut ui) = open_on_the_world(cx, world);

    ui.wait("the line saying so", |ui| ui.has(INSTALL_APP));
    ui.click(INSTALL_APP);

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/apps/ada-roundhouse/installations/new"));
    assert!(ui.has(OPEN_GIT), "and Git in Settings beside it");
}
