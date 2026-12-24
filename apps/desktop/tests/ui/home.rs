//! The app decides what Home shows and where the keys go, on an in-memory hub.

#![cfg(test)]

use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{LineCounts, Observation, Observed, ProjectId, Rev, WorkspaceId, WorkspaceStatus};
use protocol::worker::WorkerRequest;
use test_hub::TestHub;

use crate::support::{Ui, archive_elsewhere, home_row, order, sidebar_row, with_a_chat};

fn has(ui: &Ui, id: &WorkspaceId, status: WorkspaceStatus) -> bool {
    ui.view().records().workspaces().iter().any(|w| &w.id == id && w.status == status)
}

fn to_home(ui: &mut Ui) {
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
}

/// The workspace that isn't showing is first.
fn open_home_on_a_hub(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, WorkspaceId, WorkspaceId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let made = [with_a_chat(&hub, &project, "ledger"), with_a_chat(&hub, &project, "points")];
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let first = made.into_iter().find(|w| *w != showing).unwrap();
    to_home(&mut ui);
    (hub, ui, first, showing)
}

#[gpui_kit::test]
fn home_shows_in_place_of_the_workspace_until_one_is_picked(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_home_on_a_hub(cx);

    assert!(!ui.has("workspace-title"), "the workspace under it is hidden");
    assert_eq!(ui.view().selected(), Some(&second), "and still selected");
    assert!(ui.has(home_row(&first)) && ui.has(home_row(&second)));
    ui.click(home_row(&first));

    ui.wait("the workspace", |ui| ui.view().selected() == Some(&first) && ui.has("workspace-title"));
    assert!(!ui.has("home-page"));
}

/// The sidebar's rows draw them by the same rule, which its tests go through.
#[gpui_kit::test]
fn a_row_shows_its_workspaces_lines_added_and_removed(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace_id = with_a_chat(&hub, &project, "ledger");
    let lines = Observed::Current { value: LineCounts { added: 12, removed: 3 } };
    hub.observe(Observation::WorkspaceLines { workspace_id: workspace_id.clone(), lines, rev: Rev::default() });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected().is_some());

    to_home(&mut ui);

    assert!(ui.shows_label(&format!("home-lines-{workspace_id}"), "12 lines added and 3 removed"));
}

/// Asked for by another client, which the hub's records say, so none of the buttons here was pressed.
#[gpui_kit::test]
fn workspaces_being_archived_or_restored_elsewhere_say_so_where_their_buttons_were(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [going, coming, staying] = ["ledger", "points", "sidings"].map(|name| with_a_chat(&hub, &project, name));
    hub.update_workspace(&going, |w| w.status = WorkspaceStatus::Archiving);
    hub.update_workspace(&coming, |w| w.status = WorkspaceStatus::Restoring);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.view().selected().is_some());
    to_home(&mut ui);

    let button = |what: &str, id: &WorkspaceId| SharedString::from(format!("home-{what}-{id}"));
    assert!(ui.shows_label(&format!("home-doing-{going}"), "Archiving…"));
    assert!(!ui.has(button("archive", &going)), "in place of its button");
    assert!(ui.shows_label(&format!("home-doing-{coming}"), "Restoring…"));
    assert!(!ui.has(button("restore", &coming)), "in place of its button");
    assert!(ui.has(button("archive", &staying)), "the other keeps its button");

    ui.click(home_row(&coming));
    ui.wait("its history while it comes back", |ui| ui.has("restore-workspace"));
    assert!(ui.off("restore-workspace"));
    assert_eq!(hub.asked().count("Workspaces.restore"), 0);
}

#[gpui_kit::test]
fn the_list_narrows_to_what_the_search_matches_as_its_typed(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_home_on_a_hub(cx);
    let branch = ui.view().records().workspaces().iter().find(|w| w.id == first).unwrap().branch.clone();

    // Home's search has the keys, since the composer under it is hidden.
    ui.input(branch.as_str());

    ui.wait("the other workspace to go", |ui| !ui.has(home_row(&second)));
    assert!(ui.has(home_row(&first)));
}

#[gpui_kit::test]
fn the_workspaces_keys_do_nothing_while_home_hides_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, _, _) = open_home_on_a_hub(cx);
    assert!(ui.changes_open(), "it starts open");

    ui.press("secondary-shift-b");

    assert!(ui.changes_open(), "the sidebar of the workspace nobody can see stays as it was");
}

#[gpui_kit::test]
fn archiving_from_home_leaves_home_showing_with_the_keys(cx: &mut TestAppContext) {
    let (hub, mut ui, _, second) = open_home_on_a_hub(cx);
    let held =
        hub.hold_worker(|req| matches!(req, WorkerRequest::ArchiveScript(_) | WorkerRequest::RemoveWorkspace(_)));

    // The one selected, so the selection moves to another under Home once it's archived.
    ui.click(SharedString::from(format!("home-archive-{second}")));

    ui.wait("it to start archiving", |_| held.runs() == 1);
    // The record reaches the app on the hub's feed, apart from the script the hub runs, so it's waited for.
    ui.wait("its row to say so in place of the button", |ui| {
        ui.shows_label(&format!("home-doing-{second}"), "Archiving…")
    });
    held.release();
    ui.wait("its row to offer Restore", |ui| ui.has(SharedString::from(format!("home-restore-{second}"))));
    assert!(ui.has("home-page"), "the button doesn't also show the workspace, as its row would");
    ui.input("a name no workspace has");
    ui.wait("the search to still have the keys", |ui| ui.has("home-nothing"));
}

#[gpui_kit::test]
fn an_archived_row_opens_history_and_only_its_restore_button_brings_the_workspace_back(cx: &mut TestAppContext) {
    let (hub, mut ui, first, _) = open_home_on_a_hub(cx);
    hub.connector_with_seven()(&"test".into()).unwrap().workspace_archive(&first, false).unwrap();
    ui.wait("it to be archived", |ui| has(ui, &first, WorkspaceStatus::Archived) && ui.is_free());

    ui.click(home_row(&first));
    ui.wait("its read-only history", |ui| ui.view().selected() == Some(&first) && ui.has("restore-workspace"));
    assert!(ui.pane().is_none());
    assert!(has(&ui, &first, WorkspaceStatus::Archived));
    assert_eq!(hub.asked().count("Workspaces.restore"), 0);

    to_home(&mut ui);
    let held =
        hub.hold_worker(|req| matches!(req, WorkerRequest::PrepareWorkspace(_) | WorkerRequest::RestoreWorkspace(_)));
    ui.click(SharedString::from(format!("home-restore-{first}")));

    ui.wait("it to start restoring", |_| held.runs() == 1);
    // The record reaches the app on the hub's feed, apart from the checkout, so it's waited for.
    ui.wait("its row to say so in place of the button", |ui| {
        ui.shows_label(&format!("home-doing-{first}"), "Restoring…")
    });
    assert_eq!(hub.asked().count("Workspaces.restore"), 1);
    held.release();
    ui.wait("it to be restored", |ui| {
        has(ui, &first, WorkspaceStatus::Ready) && ui.is_free() && ui.has("workspace-title")
    });
    assert_eq!(ui.view().selected(), Some(&first), "it shows once it's back");
    assert!(!ui.has("home-page"));
}

/// Archived from elsewhere while Settings shows over Home, so another workspace is selected under Home.
#[gpui_kit::test]
fn going_back_from_settings_gives_homes_search_the_keys_after_the_selection_moved_under_it(cx: &mut TestAppContext) {
    let (hub, mut ui, first, second) = open_home_on_a_hub(cx);
    ui.press("secondary-,");
    ui.wait("Settings", |ui| ui.has("settings-back"));

    archive_elsewhere(&hub, &second);
    ui.wait("the other one, under Home", |ui| ui.view().selected() == Some(&first) && ui.pane().is_some());
    ui.press("escape");

    assert!(ui.has("home-page"));
    ui.input("a name no workspace has");
    ui.wait("the search to have the keys", |ui| ui.has("home-nothing"));
}

/// `fir` is archived, `elm` isn't what's searched for, and `cedar` is in another project. Each choice shows in what's
/// listed, and the order is by name rather than last active, which puts the newest first.
#[gpui_kit::test]
fn home_shows_the_search_and_choices_it_had_when_it_was_last_open(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (signals, depot) = (hub.project("signals"), hub.project("depot"));
    let [alder, birch, fir, elm] = ["alder", "birch", "fir", "elm"].map(|name| with_a_chat(&hub, &signals, name));
    let cedar = with_a_chat(&hub, &depot, "cedar");
    hub.update_workspace(&fir, |w| w.status = WorkspaceStatus::Archived);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    to_home(&mut ui);
    assert!(ui.has(home_row(&fir)), "Home includes archived workspaces by default");
    ui.input("r");
    ui.click("home-repos");
    ui.click_menu_item("signals");
    ui.click("home-archived");
    assert_eq!(ui.labels_in(crate::support::MENU), ["Showing all", "Hiding archived", "Only archived"]);
    ui.click_menu_item("Hiding archived");
    ui.click("home-sort");
    ui.click_menu_item("Name");
    ui.click(home_row(&birch));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&birch) && !ui.has("home-page"));

    to_home(&mut ui);

    assert_eq!(order(&mut ui, home_row, &[birch.clone(), alder.clone()]), [alder, birch]);
    assert!(!ui.has(home_row(&fir)) && !ui.has(home_row(&elm)) && !ui.has(home_row(&cedar)));
}

fn opened_for(ui: &mut Ui, open: impl FnOnce(&mut Ui)) -> ProjectId {
    open(ui);
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    let project = ui.cx.read_entity(&ui.dialog(), |dialog, _| dialog.project().clone());
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    project
}

#[gpui_kit::test]
fn create_opens_the_dialog_for_the_project_home_shows_or_else_the_selected_workspaces(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (signals, depot) = (hub.project("signals"), hub.project("depot"));
    with_a_chat(&hub, &signals, "ledger");
    // Not in the first project, which Create falls back to with nothing selected.
    let sidings = with_a_chat(&hub, &depot, "sidings");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.pane().is_some());
    ui.click(sidebar_row(&sidings));
    ui.wait("sidings", |ui| ui.view().selected() == Some(&sidings));
    to_home(&mut ui);

    let unchosen = opened_for(&mut ui, |ui| ui.click("home-create"));
    ui.click("home-repos");
    ui.click_menu_item("signals");
    let chosen = opened_for(&mut ui, |ui| ui.click("home-create"));
    let by_key = opened_for(&mut ui, |ui| ui.press("secondary-n"));
    let from_the_sidebar = opened_for(&mut ui, |ui| ui.click("create"));

    assert_eq!(unchosen, depot, "the selected workspace's project, with every project listed");
    assert_eq!([chosen, by_key, from_the_sidebar], [signals.clone(), signals.clone(), signals]);
    assert!(ui.has("home-page"), "the dialog closed without making one, so Home is still showing");
}

#[gpui_kit::test]
fn the_workspace_made_from_home_shows_in_its_place(cx: &mut TestAppContext) {
    let (hub, mut ui, _, _) = open_home_on_a_hub(cx);
    let before = ui.view().records().workspaces().len();
    hub.advance_clock(1_000);

    ui.click("home-create");
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    ui.click("new-workspace-create");
    let made = ui.wait_for_a_new_workspace(before);

    assert_eq!(ui.view().selected(), Some(&made));
    assert!(!ui.has("home-page"));
}
