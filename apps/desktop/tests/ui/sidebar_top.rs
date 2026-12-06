//! What's at the top of the sidebar, and how the workspaces are listed under it. Rows, their order and archiving are
//! in `sidebar.rs` and the files beside it.

#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{RepoId, WorkspaceStatus};

use crate::support::{Ui, open_on_the_world, project_row, sidebar_row, with_a_chat};

fn new_in(repo: &RepoId) -> ElementId {
    ElementId::Name(SharedString::from(format!("new-in-{repo}")))
}

/// The project the new-workspace dialog opened for, once `open` opens it. It closes it again.
fn opened_for(ui: &mut Ui, open: impl FnOnce(&mut Ui)) -> RepoId {
    open(ui);
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    let repo = ui.cx.read_entity(&ui.dialog(), |dialog, _| dialog.repo().clone());
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    repo
}

#[spec_link::spec(
    "sidebar.md",
    "the-hub-switcher-home-create-and-search-are-at-the-top-of-the-sidebar-in-that-order-above-the-workspaces"
)]
#[spec_link::spec("sidebar.md", "add-project-is-written-out-in-words-at-the-right-end-of-the-heading")]
#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "the-hub-switcher-above-home-names-the-hub-the-window-shows-and-its-menu-chooses-another"
)]
#[gpui_kit::test]
fn the_hub_switcher_then_home_create_and_search_are_above_the_heading_and_its_add_project(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = with_a_chat(&mut world, &repo, "ledger");
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the workspace", |ui| ui.has(sidebar_row(&workspace)));

    let mut tops: Vec<_> =
        ["hub-switcher", "home", "create", "search", "add-project"].map(|id| ui.bounds(id).top()).into();
    tops.extend([ui.bounds(project_row(&repo)).top(), ui.bounds(sidebar_row(&workspace)).top()]);
    let add_project = ui.label("add-project");
    let switcher = ui.label("hub-switcher");
    ui.click("home");

    assert!(tops.is_sorted(), "each below the last: {tops:?}");
    assert_eq!(add_project.as_deref(), Some("Add project"), "in words");
    assert!(switcher.is_some_and(|said| said.starts_with("Switch hub: ")), "it names the hub");
    ui.wait("Home, in the main pane", |ui| ui.has("home-page"));
}

#[spec_link::spec("sidebar.md", "create-opens-the-new-workspace-dialog-for-the-selected-workspace-s-project")]
#[spec_link::spec("sidebar.md", "the-workspaces-are-listed-by-project-under-the-heading-workspaces")]
#[gpui_kit::test]
fn create_opens_the_dialog_for_the_selected_workspaces_project_and_a_projects_button_for_that_project(
    cx: &mut TestAppContext,
) {
    let mut world = World::default();
    let (signals, depot) = (world.repo("signals"), world.repo("depot"));
    with_a_chat(&mut world, &signals, "ledger");
    let sidings = with_a_chat(&mut world, &depot, "sidings");
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("a workspace", |ui| ui.pane().is_some());
    ui.click(sidebar_row(&sidings));
    ui.wait("sidings", |ui| ui.view().selected() == Some(&sidings));

    let from_create = opened_for(&mut ui, |ui| ui.click("create"));
    let by_key = opened_for(&mut ui, |ui| ui.press("secondary-n"));
    let from_signals = opened_for(&mut ui, |ui| ui.click(new_in(&signals)));

    assert_eq!([from_create, by_key], [depot.clone(), depot.clone()], "the selected workspace's project");
    assert_eq!(from_signals, signals, "the project whose button it is");
    let heading = ui.bounds("workspaces-heading");
    let (project, workspace) = (ui.bounds(project_row(&depot)), ui.bounds(sidebar_row(&sidings)));
    assert!(project.top() >= heading.bottom(), "the projects are under the heading");
    assert!(workspace.top() >= project.bottom(), "the project's workspaces are under its row");
}

#[spec_link::spec("sidebar.md", "an-archived-workspace-isn-t-listed-in-the-sidebar")]
#[gpui_kit::test]
fn an_archived_workspace_isnt_listed_in_the_sidebar(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let listed = with_a_chat(&mut world, &repo, "ledger");
    let archived = world.workspace(&repo, "points");
    world.workspace_mut(&archived).status = WorkspaceStatus::Archived;

    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the workspace that isn't archived", |ui| ui.has(sidebar_row(&listed)));

    assert!(!ui.has(sidebar_row(&archived)));
}
