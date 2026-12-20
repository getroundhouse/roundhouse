#![cfg(test)]

use gpui_kit::TestAppContext;
use test_hub::{GithubRepositories, TestHub};

use crate::add_project::with_an_account;
use crate::support::Ui;

#[gpui_kit::test]
fn new_repositories_can_be_edited_and_are_only_created_on_confirmation(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    let hub = with_an_account(repos.clone());
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the creation action", |ui| ui.has("add-project-new"));
    ui.click("add-project-new");
    ui.wait("an owner", |ui| ui.has("add-project-new-visibility"));
    ui.click("add-project-new-name");
    ui.input("a draft");
    assert!(ui.off("repository-confirm"));
    ui.press("secondary-a");
    ui.input("draft");
    ui.click("repository-confirm");
    ui.click("edit-project-repository-0");
    ui.click("add-project-new-name");
    ui.press("secondary-a");
    ui.input("notes");
    ui.click("repository-confirm");
    assert!(!repos.exists("ada/draft") && !repos.exists("ada/notes"));
    ui.click("add-project-confirm");
    ui.wait("a project", |ui| !ui.has_dialog() && ui.view().records().projects().len() == 1);
    assert_eq!(repos.is_private("ada/notes"), Some(true));
    assert!(!repos.exists("ada/draft"));
    assert_eq!(ui.view().records().projects()[0].name, "notes");
}

#[gpui_kit::test]
fn making_a_repository_without_github_needs_a_parent_and_cancel_keeps_it_empty(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().to_owned();
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the creation action", |ui| ui.has("add-project-new"));
    ui.click("add-project-new");
    ui.click("add-project-new-name");
    ui.input("notes");
    assert!(ui.off("repository-confirm"));
    ui.click("add-project-new-in");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("a parent folder", |ui| ui.on("repository-confirm"));
    ui.click("repository-confirm");
    assert!(ui.has("project-new-0"));
    ui.click("cancel-add-project");
    assert!(ui.view().records().projects().is_empty());
    assert!(!parent.path().join("notes").exists());
}

#[gpui_kit::test]
fn choosing_a_folder_and_creating_its_github_repository_stages_one_row(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    let hub = with_an_account(repos.clone());
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("field-notes");
    std::fs::create_dir(&path).unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("a link on the same row", |ui| ui.has("link-project-folder-0"));
    ui.click("link-project-folder-0");
    ui.click("link-create");
    ui.wait("the suggested name and owner", |ui| ui.has("add-project-new-owner") && ui.on("repository-confirm"));
    ui.click("add-project-new-visibility");
    ui.click_menu_item("Public");
    ui.click("repository-confirm");
    assert!(ui.has("edit-project-repository-0") && !ui.has("project-folder-1"));
    assert!(!repos.exists("ada/field-notes") && !root.path().join("field-notes/.git").exists());
    ui.click("add-project-confirm");
    ui.wait("a linked project", |ui| !ui.has_dialog() && ui.view().records().all_repositories().len() == 1);
    assert_eq!(repos.is_private("ada/field-notes"), Some(false));
    assert!(ui.view().records().all_repositories()[0].link.github().is_some());
}

#[gpui_kit::test]
fn a_project_can_link_its_existing_folder_without_adding_a_second_repository(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    let hub = with_an_account(repos);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("notes");
    std::fs::create_dir_all(path.join(".git")).unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("a local folder", |ui| ui.has("link-project-folder-0"));
    ui.click("add-project-confirm");
    ui.wait("a project", |ui| !ui.has_dialog() && ui.view().records().projects().len() == 1);
    let id = ui.first_project_id();
    let repo = ui.view().records().all_repositories()[0].id.clone();
    crate::settings::open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    ui.click("project-repositories");
    ui.click("project-manage-repositories");
    ui.wait("the linked account", |ui| ui.has("github-repository-R_notes"));
    ui.wait("the link action", |ui| ui.has(format!("link-in-project-{repo}")));
    ui.click(format!("link-in-project-{repo}"));
    ui.click("link-existing");
    ui.click("github-repository-R_notes");
    assert!(!ui.has("github-repository-R_notes"));
    assert!(ui.view().records().all_repositories()[0].link.github().is_none());
    ui.click("add-project-confirm");
    ui.wait("a link", |ui| !ui.has_dialog() && ui.view().records().all_repositories()[0].link.github().is_some());
    assert_eq!(ui.view().records().all_repositories().len(), 1);
    assert_eq!(ui.view().records().all_repositories()[0].id, repo);
}

#[gpui_kit::test]
fn changing_the_owner_to_local_hides_visibility_and_back_discards_the_draft(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    let hub = with_an_account(repos.clone());
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the creation action", |ui| ui.has("add-project-new"));
    ui.click("add-project-new");
    ui.wait("the visibility menu", |ui| ui.has("add-project-new-visibility"));
    ui.click("add-project-new-visibility");
    ui.click_menu_item("Public");
    ui.click("add-project-new-owner");
    ui.click_menu_item("Not on GitHub");
    assert!(!ui.has("add-project-new-visibility"));
    assert!(ui.has("add-project-new-in") && ui.off("repository-confirm"));
    ui.click("repository-back");
    assert!(ui.has("add-project-new") && ui.off("add-project-confirm"));
}

#[gpui_kit::test]
fn an_older_local_hub_still_offers_existing_folders_without_creation_or_linking(cx: &mut TestAppContext) {
    use protocol::client::{ApiError, ClientRequest, ErrorCode};

    let hub = TestHub::new();
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::ListRepositoryOwners(_)),
        ApiError::new(ErrorCode::Unsupported, "unknown"),
    );
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("notes");
    std::fs::create_dir_all(path.join(".git")).unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("the existing repository", |ui| ui.on("add-project-confirm"));
    assert!(!ui.has("add-project-new") && !ui.has("link-project-folder-0"));
    ui.click("add-project-confirm");
    ui.wait("a saved project", |ui| !ui.has_dialog() && ui.view().records().projects().len() == 1);
}
