#![cfg(test)]
use gpui_kit::{TestAppContext, px, size};
use test_hub::{GithubRepositories, TestHub};

use crate::settings::open_settings;
use crate::support::Ui;

#[gpui_kit::test]
fn a_project_can_be_archived_restored_and_deleted_from_settings(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let id = hub.project("notes");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    ui.click("archive-project");
    ui.press("enter");
    assert!(!ui.has_dialog());
    assert!(ui.view().records().archived_projects().is_empty());

    ui.click("archive-project");
    ui.click("confirm");
    ui.wait("the archive", |ui| ui.has(format!("restore-project-{id}")));
    assert!(ui.view().records().projects().is_empty());

    ui.cx.simulate_window_resize(ui.handle, size(px(480.0), px(760.0)));
    ui.frame();
    ui.click("settings-back");
    assert!(!ui.has(format!("restore-project-{id}")));
    ui.click("settings-archived-projects");
    ui.click(format!("restore-project-{id}"));
    ui.wait("General", |ui| ui.has("archive-project"));

    ui.click("archive-project");
    ui.click("confirm");
    ui.wait("the project menu", |ui| ui.has(format!("archive-more-{id}")));
    ui.click(format!("archive-more-{id}"));
    ui.click_menu_item("Delete permanently…");
    ui.click("confirm");
    ui.wait("deletion", |ui| ui.view().records().project(&id).is_none());
    assert!(ui.view().records().all_repositories().is_empty());
}

#[gpui_kit::test]
fn replacing_the_last_repository_waits_for_confirmation_and_cancel_keeps_the_selection(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_other", "ada/other");
    let hub = crate::add_project::with_an_account(repos);
    let id = hub.project("notes");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    ui.click("project-repositories");
    ui.click("project-manage-repositories");
    ui.wait("the replacement", |ui| ui.has("github-repository-R_other"));
    ui.click(format!("in-project-repo-{id}"));
    ui.click("github-repository-R_other");
    ui.click("add-project-confirm");
    ui.click("cancel");
    assert!(ui.has("add-project-dialog"));
    assert_eq!(ui.view().records().repositories(&id).next().unwrap().name, "notes");
    ui.click("add-project-confirm");
    ui.click("confirm");
    // The dialog closes on the reply, which can come before the records say what the edit did.
    ui.wait("the replacement only", |ui| {
        !ui.has_dialog() && ui.view().records().repositories(&id).map(|r| r.name.as_str()).eq(["other"])
    });
}

#[gpui_kit::test]
fn view_workspaces_opens_the_archive_and_restore_brings_the_project_back_too(cx: &mut TestAppContext) {
    use crate::support::{home_row, with_a_chat};

    let hub = TestHub::builder().build();
    let project = hub.project("notes");
    let workspace = with_a_chat(&hub, &project, "cedar");
    let other = hub.project("other");
    let active = with_a_chat(&hub, &other, "ash");
    let archived = with_a_chat(&hub, &other, "fir");
    crate::support::archive_elsewhere(&hub, &archived);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the active workspace", |ui| ui.pane().is_some());
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("archive-project");
    ui.click("confirm");
    ui.wait("the archived project", |ui| ui.has(format!("archive-more-{project}")));
    ui.click(format!("archive-more-{project}"));
    ui.click_menu_item("View workspaces");
    ui.wait("the project's history", |ui| ui.has(home_row(&workspace)));
    assert!(!ui.has(home_row(&archived)) && !ui.has(home_row(&active)));
    assert!(ui.shows_label("home-archived", "Only archived"));
    ui.click(home_row(&workspace));
    ui.wait("the archived workspace", |ui| ui.has("restore-workspace"));
    ui.click("restore-workspace");
    ui.wait("confirmation before restoring the project", |ui| ui.has("confirm"));
    ui.click("confirm");
    ui.wait("the restored workspace", |ui| ui.view().selected() == Some(&workspace) && ui.pane().is_some());
    assert!(ui.view().records().archived_projects().is_empty());
}

#[gpui_kit::test]
fn the_work_warning_keeps_details_out_and_only_an_explicit_choice_discards_work(cx: &mut TestAppContext) {
    use protocol::client::records::{ChangeProject, ProjectChange};
    use protocol::client::{ApiError, ClientRequest, ErrorCode};

    let hub = TestHub::new();
    let id = hub.project("notes");
    hub.wire().refuse(
        |r| {
            matches!(
                r,
                ClientRequest::ChangeProject(ChangeProject { change: ProjectChange::Archive { force: false }, .. })
            )
        },
        ApiError::new(ErrorCode::NeedsForce, "Uncommitted changes in cedar"),
    );
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    for discard in [false, true] {
        ui.click("archive-project");
        ui.click("confirm");
        ui.wait("the warning", |ui| ui.texts_shown().contains("Discard and archive"));
        assert!(!ui.texts_shown().contains("cedar"));
        if discard {
            ui.click("confirm");
            ui.wait("the archived project", |ui| ui.has(format!("restore-project-{id}")));
        } else {
            ui.press("enter");
            assert!(!ui.has_dialog());
            assert!(ui.view().records().archived_projects().is_empty());
        }
    }
}

#[gpui_kit::test]
fn deleting_one_archived_workspace_returns_to_home_and_keeps_the_project(cx: &mut TestAppContext) {
    use crate::support::{archive_elsewhere, home_row, with_a_chat};

    let hub = TestHub::new();
    let project = hub.project("notes");
    let workspace = with_a_chat(&hub, &project, "cedar");
    let other = with_a_chat(&hub, &project, "birch");
    archive_elsewhere(&hub, &workspace);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the remaining workspace", |ui| ui.pane().is_some());
    ui.click("home");
    ui.click(home_row(&workspace));
    ui.wait("the archive", |ui| ui.has("archived-workspace-more"));
    ui.click("archived-workspace-more");
    ui.click_menu_item("Delete permanently…");
    ui.click("confirm");
    ui.wait("Home after deletion", |ui| ui.has("home-page") && ui.view().records().workspace(&workspace).is_none());
    assert!(ui.has(home_row(&other)));
    assert_eq!(ui.view().records().projects()[0].id, project);
}
