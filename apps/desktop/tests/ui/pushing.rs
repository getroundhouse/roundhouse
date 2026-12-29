#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::fixtures::observed;
use protocol::model::{GithubRepositoryName, InstalledApp, Reach, SessionStatus};
use test_hub::TestHub;

use crate::support::Ui;

const BLOCKED: &str = "push-blocked";
const OPEN_GIT: &str = "warning-open-git";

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

    assert!(!ui.has(BLOCKED), "the machine uses its own login");
}

#[gpui_kit::test]
fn a_workspace_says_why_agents_cant_push_and_its_card_opens_git(cx: &mut TestAppContext) {
    use protocol::model::{Observation, ProviderDeclaration, Rev};
    use protocol::provider::{Capabilities, WorkerEnvironment};

    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("cli");
    hub.prepare_preview_providers(&project);
    let workspace = hub.workspace(&project, "ledger");
    hub.update_workspace(&workspace, |w| w.provider = "remote".into());
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repository = GithubRepositoryName::named("cli/cli");
    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let reach = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    hub.observe(observed::reach(repo.as_str(), reach));
    let mut ui = Ui::open_with_provider_list(cx, &hub);

    ui.wait("the warning", |ui| ui.has(BLOCKED));
    ui.hover("workspace-title");
    ui.wait_out_a_tooltip();
    ui.wait("the saved provider label on the card", |ui| {
        ui.label("Runs on").as_deref() == Some("Runs on Linux sandbox")
    });
    ui.hover("send");
    ui.wait_out_a_tooltip();

    hub.observe(Observation::ProviderDeclared {
        name: "remote".into(),
        declaration: observed::current(ProviderDeclaration {
            info: None,
            capabilities: Capabilities::default(),
            environment: WorkerEnvironment::default(),
        }),
        rev: Rev::default(),
    });
    ui.wait("the worker uses its own login", |ui| !ui.has(BLOCKED));
    assert!(matches!(ui.view().records().github_reach(&repo), Some(Reach::Refused { .. })));
    hub.observe(observed::managed_provider("remote"));
    ui.wait("the managed worker warning returns", |ui| ui.has(BLOCKED));
    ui.hover(BLOCKED);
    ui.wait_out_a_tooltip();
    let installs = ui.has(("warning-on-github", 0usize));
    ui.click(OPEN_GIT);

    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    assert!(ui.has("settings-back"), "in Settings, with the way back");
    assert!(!installs, "a token's warning has no way to an app's page");
}

#[gpui_kit::test]
fn the_keyboard_opens_the_installation_and_escape_closes_its_card(cx: &mut TestAppContext) {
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

    ui.wait("the warning", |ui| ui.has(BLOCKED));
    ui.open_again_on();
    ui.wait("the warning on return", |ui| ui.has(BLOCKED));
    assert!((0..40).any(|_| {
        ui.press("tab");
        ui.visible("workspace-card")
    }));
    ui.press("tab");
    ui.press("enter");

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/apps/ada-roundhouse/installations/new"));
    assert!(ui.has(OPEN_GIT), "and Git in Settings beside it");
    ui.press("escape");
    assert!(!ui.has("workspace-card"));
    assert!(ui.has(BLOCKED));
}

#[gpui_kit::test]
fn the_read_warning_survives_push_recovery(cx: &mut TestAppContext) {
    use protocol::model::{GithubLoginKind, Observation, RepositoryUnseen, Rev};
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("app"), "ledger");
    hub.observe(observed::managed_provider("remote"));
    hub.update_workspace(&workspace, |w| w.provider = "remote".into());
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    let repository = GithubRepositoryName::named("adalabs/app");
    let approval = "https://github.com/settings/connections/applications/made-up";
    hub.set_repository_unseen(
        &workspace,
        RepositoryUnseen {
            account: None,
            repository: repository.clone(),
            username: "ada".into(),
            login: GithubLoginKind::SignIn,
            installation: None,
            said: "Repository not found".into(),
            approve_at: Some(approval.into()),
        },
    );
    let denied = Reach::TokenRefused { repository: repository.clone(), username: "ada".into(), installation: None };
    hub.observe(observed::reach(repo.as_str(), denied));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the warning", |ui| ui.has(BLOCKED));
    ui.hover("workspace-title");
    ui.wait_out_a_tooltip();
    ui.click(("warning-on-github", 0usize));
    assert_eq!(ui.cx.opened_url().as_deref(), Some(approval));
    hub.observe(observed::reach(repo.as_str(), Reach::Pushes { repository, username: "ada".into() }));
    ui.wait("only the read warning", |ui| !ui.has(BLOCKED) && ui.has(OPEN_GIT));
    hub.observe(Observation::WorkspaceRepositoryUnseen {
        workspace_id: workspace,
        unseen: observed::current(None),
        rev: Rev::default(),
    });
    ui.wait("the card without warnings", |ui| ui.visible("workspace-card") && !ui.has(OPEN_GIT));
}

#[gpui_kit::test]
fn a_push_warning_and_the_hub_share_a_narrow_header_without_moving_the_chat(cx: &mut TestAppContext) {
    use gpui_kit::{AppContext as _, px, size};
    let hub = TestHub::new();
    let project = hub.project("app");
    let workspace = hub.workspace(&project, "a-long-workspace-name-that-needs-to-shorten");
    hub.observe(observed::managed_provider("remote"));
    hub.update_workspace(&workspace, |w| w.provider = "remote".into());
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let repo = hub.workspace_record(&workspace).repository_id.unwrap();
    let reach = Reach::TokenRefused {
        repository: GithubRepositoryName::named("signals/app"),
        username: "ada".into(),
        installation: None,
    };
    hub.observe(observed::reach(repo.as_str(), reach));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the push warning and chat", |ui| ui.has(BLOCKED) && ui.has("send"));
    ui.click("toggle-sidebar");
    ui.cx.update_window(ui.handle, |_, window, _| window.resize(size(px(480.0), px(720.0)))).unwrap();
    let composer = ui.bounds(look::Region::Composer.id());
    let view = ui.view.clone();
    ui.cx.update_entity(&view, |app, cx| app.show_stopped(desktop::app::StoppedHub::Own, cx));
    let status = ui.bounds("compact-hub");
    let title = ui.bounds("workspace-title");
    let push = ui.bounds(BLOCKED);
    assert_eq!(title.left(), status.right() + px(16.0));
    assert!(title.right() <= push.left());
    assert!(push.right() < ui.bounds("toggle-diff").left());
    assert_eq!(ui.bounds(look::Region::Composer.id()), composer);
}
