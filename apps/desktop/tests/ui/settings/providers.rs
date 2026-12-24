#![cfg(test)]

use gpui_kit::{TestAppContext, px, size};
use protocol::client::ClientRequest;
use protocol::client::providers::{ProvidersClient, StorageOutcome};
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

fn open_providers(ui: &mut Ui<'_>) {
    open_settings(ui);
    ui.click("settings-page-providers");
}

#[gpui_kit::test]
fn the_open_provider_and_tab_survive_resizing_without_changing_the_hub_default(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(860.0)));
    ui.click("settings-page-providers");
    ui.wait("the Local settings beside the list", |ui| ui.has("test-provider") && ui.has("provider-local"));
    assert!(!ui.has("all-connections"));
    assert!(!ui.has("Machine sizes"));
    ui.click("provider-remote");
    ui.click("Machine sizes");
    assert!(ui.bounds("provider-remote").right() < ui.bounds("add-size").left());
    assert!(ui.view().records().providers().iter().any(|p| p.is_default && p.name.is_local()));
    ui.cx.simulate_window_resize(ui.handle, size(px(1040.0), px(760.0)));
    ui.wait("the same tab on its own page", |ui| ui.has("all-connections") && ui.has("add-size"));
    assert!(!ui.has("provider-remote"));
    ui.click("all-connections");
    assert!(ui.has("provider-remote"));
    assert!(!ui.has("test-provider"));
    ui.click("provider-remote");
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(860.0)));
    ui.wait("the list beside the remote provider", |ui| ui.has("provider-local") && ui.has("Machine sizes"));
    assert!(!ui.has("all-connections"));
    ui.click("provider-local");
    assert!(!ui.has("Machine sizes"));
}

#[gpui_kit::test]
fn changing_the_default_keeps_provider_settings_open(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    ui.wait("provider preferences", |ui| ui.has("preferences"));
    ui.click("preferences");
    ui.pick_item("hub-default", "remote, Build Studio");
    ui.wait("the new hub default", |ui| ui.texts_shown().contains("Default · remote"));
    ui.wait("provider settings stay open", |ui| ui.on("hub-default"));
    assert!(!ui.has("Machine sizes"));
    ui.click("provider-remote");
    assert!(ui.has("Machine sizes"));
    assert!(!ui.has("provider-access"));
}

#[gpui_kit::test]
fn a_local_connection_test_replaces_the_live_status_on_each_tab(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    let hold = hub.wire().hold(|r| matches!(r, protocol::client::ClientRequest::ChangeProvider(_)));
    ui.wait("Local tabs", |ui| ui.has("Agent installations"));
    for tab in ["General", "local-git", "Agent installations"] {
        ui.click(tab);
        hold.hold();
        ui.click("test-provider");
        ui.wait("Local testing", |ui| hold.held() == 1 && ui.has("provider-testing"));
        assert!(!ui.has("provider-status"));
        hold.let_go();
        ui.wait("Local passed", |ui| ui.has("provider-test-passed"));
        assert!(!ui.has("provider-status"));
    }
}

#[gpui_kit::test]
fn a_lone_provider_keeps_the_list_and_opens_on_its_own_page_only_when_narrow(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    ui.wait("remote provider", |ui| ui.has("provider-remote"));
    ui.click("provider-remote");
    ui.click("remove-provider");
    ui.click("confirm-remove-provider");
    ui.wait("Local beside the list", |ui| {
        matches!(ui.view().records().providers(), [only] if only.name.is_local())
            && !ui.has("provider-remote")
            && ui.on("add-provider")
            && !ui.has("hub-default")
            && ui.on("test-provider")
    });
    assert!(ui.has("provider-local"));
    assert!(ui.has("preferences"));
    assert!(!ui.has("all-connections"));
    assert!(!ui.has("Machine sizes"));
    ui.cx.simulate_window_resize(ui.handle, size(px(1040.0), px(760.0)));
    ui.wait("just the list", |ui| ui.has("provider-local") && !ui.has("test-provider"));
    ui.click("provider-local");
    ui.wait("Local with a way back", |ui| ui.on("test-provider") && ui.has("all-connections"));
    assert!(!ui.has("provider-local"));
    ui.click("all-connections");
    ui.wait("the list and Add provider", |ui| ui.has("provider-local") && ui.on("add-provider"));
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(860.0)));
    ui.wait("Local beside the list again", |ui| ui.has("provider-local") && ui.on("test-provider"));
    ui.click("add-provider");
    ui.click("confirm-add-provider");
    ui.wait("a choice of providers", |ui| {
        let row = ui
            .view()
            .records()
            .providers()
            .iter()
            .find(|p| p.label() == "Microsandbox")
            .map(|p| format!("provider-{}", p.name));
        ui.has("provider-local") && row.is_some_and(|id| ui.has(id))
    });
    assert!(ui.has("preferences"));
}

#[gpui_kit::test]
fn adding_a_dedicated_provider_limits_the_list_and_removing_it_reaches_clients(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let other = hub.project("timetable");
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    ui.wait("provider list", |ui| ui.on("add-provider"));
    ui.click("add-provider");
    ui.pick_item("new-access", "roundhouse");
    ui.click("confirm-add-provider");
    ui.wait("a new connection", |ui| ui.view().records().providers().iter().any(|p| p.label() == "Microsandbox"));
    let id = ui.view().records().providers().iter().find(|p| p.label() == "Microsandbox").unwrap().name.clone();
    let row = || format!("provider-{id}");
    ui.click(format!("settings-page-project-{other}"));
    ui.click("project-providers");
    assert!(!ui.has(row()));
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    ui.wait("only the chosen project sees it", |ui| ui.has(row()));
    ui.click("manage-providers");
    ui.wait("new provider in hub list", |ui| ui.has(row()));
    ui.click(row());
    ui.click("provider-name");
    ui.press("secondary-a");
    ui.input("Build farm");
    ui.click("save-provider-name");
    // Remove takes its revision from the provider list, which can trail the records.
    ui.wait("renamed connection", |ui| {
        ui.view().records().providers().iter().any(|p| p.name == id && p.label() == "Build farm")
            && ui.label(row()).is_some_and(|label| label.starts_with("Build farm,"))
            && ui.on("remove-provider")
    });
    ui.click("remove-provider");
    ui.click("confirm-remove-provider");
    ui.wait("the provider disappears", |ui| ui.has("add-provider") && !ui.has(row()));
}

#[gpui_kit::test]
fn removing_a_provider_leaves_a_later_selection_open(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    let id = ui.view().records().providers().iter().find(|p| p.label() == "Release builds").unwrap().name.clone();
    let row = || format!("provider-{id}");
    ui.wait("Release builds row", |ui| ui.has(row()));
    ui.click(row());
    let hold = hub.wire().hold(|r| matches!(r, ClientRequest::ChangeProvider(_)));
    ui.click("remove-provider");
    ui.click("keep-provider");
    assert_eq!(hold.held(), 0);
    assert!(ui.has(row()));
    ui.click("remove-provider");
    ui.click("confirm-remove-provider");
    ui.wait("the request to remove Release builds", |_| hold.held() == 1);
    ui.click("provider-local");
    hold.let_go();
    ui.wait("only Linux sandbox and Local remain", |ui| ui.on("test-provider") && !ui.has(row()));
    assert!(ui.has("provider-remote"));
    assert!(!ui.has("Machine sizes"));
    assert!(ui.has("provider-access"));
}

#[gpui_kit::test]
fn a_project_login_is_saved_before_offering_to_switch_running_workspaces(cx: &mut TestAppContext) {
    use protocol::client::github_accounts::GithubLoginPreview;
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    hub.prepare_preview_logins(&project);
    let client = hub.connect("test").unwrap();
    let preview = || {
        client
            .call(GithubLoginPreview::Project { project: project.clone(), account: Some("gh-grace".into()) })
            .unwrap()
            .workspaces
    };
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.pick_item("project-github", "grace, Token");
    ui.wait("the inline action", |ui| ui.on("apply-github-now"));
    assert!(ui.on("project-github"));
    assert_eq!(hub.projects()[0].github_account, Some("gh-grace".into()));
    assert_eq!(hub.hub_settings().github.unwrap().account, Some("gh-ada".into()));
    assert_eq!(preview().len(), 2);
    ui.click("apply-github-now");
    ui.wait("the action to go away", |ui| !ui.has("apply-github-now"));
    assert!(preview().is_empty());
    ui.pick_item("project-github", "Hub default, ada");
    ui.wait("inheriting the default again", |ui| ui.on("apply-github-now"));
    assert_eq!(hub.projects()[0].github_account, None);
}

#[gpui_kit::test]
fn a_delayed_workspace_count_does_not_block_the_save_or_follow_the_person_to_another_page(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    hub.prepare_preview_logins(&project);
    let hold = hub.wire().hold(|r| matches!(r, ClientRequest::GithubLoginPreview(_)));
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.pick_item("project-github", "grace, Token");
    ui.wait("the preview to reach the wire", |ui| hold.held() == 1 && ui.on("project-github"));
    assert_eq!(hub.projects()[0].github_account, Some("gh-grace".into()));
    ui.click("settings-page-providers");
    ui.wait("remote provider", |ui| ui.has("provider-remote"));
    ui.click("provider-remote");
    hold.let_go();
    ui.click("test-provider");
    ui.wait("the connection test to finish", |ui| ui.has("provider-test-passed"));
    assert!(!ui.has("provider-github"));
    assert!(!ui.has("apply-github-now"));
}

#[gpui_kit::test]
fn the_script_picker_and_both_machine_pages_work_without_provider_records(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    let mut ui = Ui::open_with_provider_list(cx, &hub);
    open_settings(&mut ui);
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(1000.0)));
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-scripts");
    ui.wait("script variables", |ui| ui.on("show-variables"));
    ui.click("show-variables");
    ui.wait("the shared default", |ui| ui.on("preview-provider") && ui.texts_shown().contains("Linux sandbox"));
    ui.hover("ROUNDHOUSE_HUB_NAME");
    ui.click("value-ROUNDHOUSE_HUB_NAME");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Ada’s MacBook Pro"));
    assert!(ui.has("ROUNDHOUSE_PROVIDER_ID"));
    assert!(ui.has("ROUNDHOUSE_PROVIDER_NAME"));
    assert!(ui.has("ROUNDHOUSE_PROVIDER_TYPE"));
    assert!(!ui.has("size") && !ui.has("size-Large"));
    ui.pick_item("preview-provider", "Release builds, Build Studio");
    ui.wait("the project provider", |ui| ui.texts_shown().contains("Release builds"));
    ui.click("project-providers");
    ui.wait("project machines", |ui| ui.on("provider-remote"));
    ui.click("provider-remote");
    ui.wait("the size and image options", |ui| ui.has("rebuild") && ui.on("size"));
    ui.pick_item("size", "Large, 8 CPUs  ·  16 GiB");
    ui.wait("the project uses the shared preset", |_| {
        hub.projects()[0].machines.get(&"remote".into()).is_some_and(|m| m.preset.as_deref() == Some("Large"))
    });

    ui.click("settings-page-providers");
    ui.wait("hub providers", |ui| ui.on("provider-remote"));
    ui.click("provider-remote");
    let before = hub.asked().count("change_provider");
    ui.click("test-provider");
    ui.wait("the saved connection passed", |ui| ui.has("provider-test-passed"));
    assert_eq!(hub.asked().count("change_provider"), before + 1, "Provider 1 still needs the control call");
    ui.click("Machine sizes");
    assert!(ui.has("size-Large"));
    ui.click("preferences");
    ui.pick_item("hub-default", "Local");
    ui.wait("the default switched", |ui| ui.texts_shown().contains("Default · Local"));
    ui.click("provider-remote");
    ui.click("General");
    ui.wait("the old default can now be restricted", |ui| ui.has("provider-access"));
    assert!(ui.view().records().providers().is_empty());
}

#[gpui_kit::test]
fn local_chooses_a_github_login_for_the_hub_and_links_to_git_settings(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = Ui::open_with_provider_list(cx, &hub);
    open_providers(&mut ui);
    ui.wait("Local tabs", |ui| ui.has("local-git"));
    ui.click("local-git");
    ui.wait("the machine login", |ui| ui.has("local-github-machine") && ui.on("local-use-project"));
    ui.click("local-use-project");
    ui.wait("project accounts", |ui| ui.has("local-github-project") && ui.on("local-use-machine"));
    assert_eq!(hub.hub_settings().local_project_github, Some(true));
    ui.click("local-git-settings");
    ui.wait("Git settings", |ui| ui.has("git-default"));
    ui.click("settings-page-providers");
    ui.wait("Local tabs", |ui| ui.has("local-git"));
    ui.click("local-git");
    ui.wait("the saved login", |ui| ui.has("local-github-project") && ui.on("local-use-machine"));
    ui.click("local-use-machine");
    ui.wait("the machine login again", |ui| ui.has("local-github-machine") && ui.on("local-use-project"));
    hub.wire().respond_seven("HubSwitches.set", protocol::client::switches::SetOutcome::Unavailable);
    ui.click("local-use-project");
    ui.wait("the refusal", |ui| ui.has("provider-error") && ui.on("local-use-project"));
    assert!(ui.has("local-github-machine"));
    assert_eq!(hub.hub_settings().local_project_github, Some(false));
}

#[gpui_kit::test]
fn local_storage_stays_on_general_and_only_changes_on_save(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = Ui::open_with_provider_list(cx, &hub);
    open_providers(&mut ui);
    ui.wait("the default folder", |ui| ui.has("local-default-folder"));
    assert!(!ui.has("local-git-settings"));
    ui.click("change-folder");
    assert!(ui.has("browse-folder"));
    assert!(ui.off("reset-folder"));
    ui.input("/Volumes/Workshop/roundhouse");
    ui.wait("the folder can be reset", |ui| ui.on("reset-folder"));
    ui.click("save-storage");
    ui.wait("the saved folder", |ui| !ui.has("save-storage") && ui.has("local-custom-folder"));
    ui.click("change-folder");
    ui.click("reset-folder");
    assert!(ui.off("reset-folder"));
    ui.click("cancel-storage");
    assert!(ui.has("local-custom-folder"));
    ui.click("local-git");
    assert!(!ui.has("change-folder"));
    ui.click("General");
    ui.wait("the same folder on reopening General", |ui| ui.has("local-custom-folder"));
    ui.click("change-folder");
    ui.click("reset-folder");
    ui.click("save-storage");
    ui.wait("back at the default", |ui| !ui.has("save-storage") && ui.has("local-default-folder"));
}

fn change_storage_folder(ui: &mut Ui<'_>, folder: &str) {
    ui.click("change-folder");
    ui.wait("the folder form", |ui| ui.on("save-storage"));
    ui.press("secondary-a");
    ui.input(folder);
    ui.click("save-storage");
}

#[gpui_kit::test]
fn a_storage_folder_saved_after_escape_still_shows_on_the_page(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    ui.wait("the default folder", |ui| ui.has("local-default-folder") && ui.on("change-folder"));
    let held = hub.wire().hold_seven_requests("Providers.change_storage");

    change_storage_folder(&mut ui, "/elsewhere/roundhouse");
    ui.wait("the save on its way", |ui| held.held() == 1 && ui.off("cancel-storage"));
    ui.press("escape");
    ui.wait("the form put away", |ui| !ui.has("save-storage"));
    assert!(ui.has("local-default-folder"));
    let read = hub.wire().hold_seven_requests("Providers.storage");
    held.let_go();
    ui.wait("the read after saving", |ui| read.held() == 1 && ui.has("local-default-folder"));
    read.let_go();
    ui.wait("the new folder", |ui| ui.has("local-custom-folder"));
}

#[gpui_kit::test]
fn retrying_a_failed_read_after_a_storage_conflict_checks_the_folder_before_saving_again(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_providers(&mut ui);
    ui.wait("the default folder", |ui| ui.has("local-default-folder") && ui.on("change-folder"));
    let elsewhere = hub.connector_with_seven()(&"elsewhere".into()).unwrap();
    let saved = || elsewhere.send(|api: ProvidersClient| api.storage()).wait().unwrap();
    let revision = saved().revision;
    let theirs = elsewhere.send(|api: ProvidersClient| api.change_storage("/theirs".into(), revision)).wait();
    assert!(matches!(theirs, Ok(StorageOutcome::Saved(_))));

    hub.wire().disconnect_after_next_seven("Providers.storage");
    change_storage_folder(&mut ui, "/ours");
    ui.wait("the failed read", |ui| ui.has("storage-error") && ui.has("retry-folder"));
    let read = hub.wire().hold_seven_requests("Providers.storage");
    ui.click("save-storage");
    ui.wait("the read after the conflict", |ui| read.held() == 1 && ui.off("cancel-storage"));
    read.let_go();
    ui.wait("where it went instead", |ui| ui.has("storage-error") && ui.has("local-custom-folder"));
    assert_eq!(hub.asked().count("Providers.change_storage"), 2, "the retry only reads");
    assert_eq!(saved().folder, "/theirs");
    ui.click("save-storage");

    ui.wait("the form put away", |ui| !ui.has("save-storage"));
    assert_eq!(saved().folder, "/ours");
}
