//! The app decides what Home shows and where the keys go, so most open on a fake hub. Archiving and restoring need the
//! real one.

#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{LineCounts, Observation, Observed, RepoId, Rev, WorkspaceId, WorkspaceStatus};

use crate::support::{
    FakeHub, Held, Stack, Ui, archive_elsewhere, home_row, open_on_the_world, order, sidebar_row, with_a_chat,
};

fn has(ui: &Ui, id: &WorkspaceId, status: WorkspaceStatus) -> bool {
    ui.view().records().workspaces().iter().any(|w| &w.id == id && w.status == status)
}

fn to_home(ui: &mut Ui) {
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
}

/// The second showing. Returns them.
fn open_home<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> (Ui<'a>, WorkspaceId, WorkspaceId) {
    let mut ui = Ui::open_with_a_repository(cx, stack);
    let first = ui.new_workspace();
    let second = ui.new_workspace();
    to_home(&mut ui);
    (ui, first, second)
}

/// The workspace that isn't showing is first.
fn open_home_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, WorkspaceId, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let made = [with_a_chat(&mut world, &repo, "ledger"), with_a_chat(&mut world, &repo, "points")];
    let (fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let first = made.into_iter().find(|w| *w != showing).unwrap();
    to_home(&mut ui);
    (fake, ui, first, showing)
}

#[spec_link::spec(
    "home.md",
    "home-at-the-top-of-the-sidebar-shows-every-workspace-in-one-list-in-the-main-pane-beside-the-sidebar"
)]
#[spec_link::spec("home.md", "each-row-is-a-workspace-with-its-mark-its-name-and-its-project")]
#[gpui_kit::test]
fn home_shows_in_place_of_the_workspace_until_one_is_picked(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_home_on_a_fake_hub(cx);

    assert!(!ui.has("workspace-title"), "the workspace under it is hidden");
    assert_eq!(ui.view().selected(), Some(&second), "and still selected");
    assert!(ui.has(home_row(&first)) && ui.has(home_row(&second)));
    ui.click(home_row(&first));

    ui.wait("the workspace", |ui| ui.view().selected() == Some(&first) && ui.has("workspace-title"));
    assert!(!ui.has("home-page"));
}

/// The sidebar's rows draw them by the same rule, which its tests go through.
#[spec_link::spec("home.md", "a-row-shows-where-its-workspace-stands-as-its-row-in-the-sidebar-does")]
#[gpui_kit::test]
fn a_row_shows_its_workspaces_lines_added_and_removed(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace_id = with_a_chat(&mut world, &repo, "ledger");
    let lines = Observed::Current { value: LineCounts { added: 12, removed: 3 } };
    world.observations =
        vec![Observation::WorkspaceLines { workspace_id: workspace_id.clone(), lines, rev: Rev::new(1) }];
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the workspace", |ui| ui.view().selected().is_some());

    to_home(&mut ui);

    assert!(ui.shows_label(&format!("home-lines-{workspace_id}"), "12 lines added and 3 removed"));
}

/// Asked for by another client, which the hub's records say, so none of the buttons here was pressed.
#[spec_link::spec("home.md", "a-row-s-button-archives-its-workspace-and-home-stays-showing")]
#[spec_link::spec(
    "home.md",
    "archived-workspaces-are-listed-on-home-and-nowhere-else-once-you-choose-to-show-them-and-clicking-one-brings-it-back"
)]
#[spec_link::spec(
    "sidebar/archiving.md",
    "while-the-app-is-making-archiving-or-restoring-a-workspace-it-won-t-start-making-archiving-or-restoring-another-until-that-s-done"
)]
#[gpui_kit::test]
fn workspaces_being_archived_or_restored_elsewhere_say_so_where_their_buttons_were(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let [going, coming, staying] = ["ledger", "points", "sidings"].map(|name| with_a_chat(&mut world, &repo, name));
    world.workspace_mut(&going).status = WorkspaceStatus::Archiving;
    world.workspace_mut(&coming).status = WorkspaceStatus::Restoring;
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("a workspace", |ui| ui.view().selected().is_some());
    to_home(&mut ui);

    ui.click("home-archived");
    ui.click_menu_item("Showing all");

    let button = |what: &str, id: &WorkspaceId| SharedString::from(format!("home-{what}-{id}"));
    assert!(ui.shows_label(&format!("home-doing-{going}"), "Archiving…"));
    assert!(!ui.has(button("archive", &going)), "in place of its button");
    assert!(ui.shows_label(&format!("home-doing-{coming}"), "Restoring…"));
    assert!(!ui.has(button("restore", &coming)), "in place of its button");
    assert!(ui.has(button("archive", &staying)), "the other keeps its button");
}

#[spec_link::spec("home.md", "the-search-along-the-top-narrows-the-list-as-you-type")]
#[gpui_kit::test]
fn the_list_narrows_to_what_the_search_matches_as_its_typed(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = open_home_on_a_fake_hub(cx);
    let branch = ui.view().records().workspaces().iter().find(|w| w.id == first).unwrap().branch.clone();

    // Home's search has the keys, since the composer under it is hidden.
    ui.input(branch.as_str());

    ui.wait("the other workspace to go", |ui| !ui.has(home_row(&second)));
    assert!(ui.has(home_row(&first)));
}

#[spec_link::spec(
    "home.md",
    "home-at-the-top-of-the-sidebar-shows-every-workspace-in-one-list-in-the-main-pane-beside-the-sidebar"
)]
#[gpui_kit::test]
fn the_workspaces_keys_do_nothing_while_home_hides_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, _, _) = open_home_on_a_fake_hub(cx);
    assert!(ui.changes_open(), "it starts open");

    ui.press("secondary-shift-b");

    assert!(ui.changes_open(), "the sidebar of the workspace nobody can see stays as it was");
}

#[spec_link::spec("home.md", "a-row-s-button-archives-its-workspace-and-home-stays-showing")]
#[gpui_kit::test]
fn archiving_from_home_leaves_home_showing_with_the_keys(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let held = Held::archive(&stack);
    let (mut ui, _, second) = open_home(cx, &stack);

    // The one selected, so the selection moves to another under Home once it's archived.
    ui.click(SharedString::from(format!("home-archive-{second}")));

    ui.wait("it to start archiving", |_| held.runs() == 1);
    // The record reaches the app on the hub's feed, apart from the script the hub runs, so it's waited for.
    ui.wait("its row to say so in place of the button", |ui| {
        ui.shows_label(&format!("home-doing-{second}"), "Archiving…")
    });
    held.release();
    ui.wait("it to be archived", |ui| has(ui, &second, WorkspaceStatus::Archived) && !ui.has(home_row(&second)));
    assert!(ui.has("home-page"), "the button doesn't also show the workspace, as its row would");
    ui.input("a name no workspace has");
    ui.wait("the search to still have the keys", |ui| ui.has("home-nothing"));
}

#[spec_link::spec(
    "home.md",
    "archived-workspaces-are-listed-on-home-and-nowhere-else-once-you-choose-to-show-them-and-clicking-one-brings-it-back"
)]
#[gpui_kit::test]
fn an_archived_row_says_its_being_restored_until_it_is(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let (mut ui, first, _) = open_home(cx, &stack);
    stack.client().workspace_archive(&first, false).unwrap();
    ui.wait("it to be archived", |ui| has(ui, &first, WorkspaceStatus::Archived) && ui.view().busy.is_free());
    let held = Held::checkout(&stack);
    ui.click("home-archived");
    ui.click_menu_item("Showing all");

    ui.click(SharedString::from(format!("home-restore-{first}")));

    ui.wait("it to start restoring", |_| held.runs() == 1);
    // The record reaches the app on the hub's feed, apart from the checkout, so it's waited for.
    ui.wait("its row to say so in place of the button", |ui| {
        ui.shows_label(&format!("home-doing-{first}"), "Restoring…")
    });
    held.release();
    ui.wait("it to be restored", |ui| has(ui, &first, WorkspaceStatus::Ready) && ui.view().busy.is_free());
    assert_eq!(ui.view().selected(), Some(&first), "it shows once it's back");
    assert!(!ui.has("home-page"));
}

/// Archived from elsewhere while Settings shows over Home, so another workspace is selected under Home.
#[spec_link::spec("home.md", "the-search-along-the-top-narrows-the-list-as-you-type")]
#[gpui_kit::test]
fn going_back_from_settings_gives_homes_search_the_keys_after_the_selection_moved_under_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, first, second) = open_home_on_a_fake_hub(cx);
    ui.press("secondary-,");
    ui.wait("Settings", |ui| ui.has("settings-back"));

    archive_elsewhere(&mut ui, &second);
    ui.wait("the other one, under Home", |ui| ui.view().selected() == Some(&first) && ui.pane().is_some());
    ui.press("escape");

    assert!(ui.has("home-page"));
    ui.input("a name no workspace has");
    ui.wait("the search to have the keys", |ui| ui.has("home-nothing"));
}

/// `fir` is archived, `elm` isn't what's searched for, and `cedar` is in another project. Each choice shows in what's
/// listed, and the order is by name rather than last active, which puts the newest first.
#[spec_link::spec("home.md", "home-shows-what-it-showed-the-last-time-it-was-open")]
#[spec_link::spec("home.md", "beside-the-search-you-choose-what-the-list-shows-and-its-order")]
#[gpui_kit::test]
fn home_shows_the_search_and_choices_it_had_when_it_was_last_open(cx: &mut TestAppContext) {
    let mut world = World::default();
    let (signals, depot) = (world.repo("signals"), world.repo("depot"));
    let [alder, birch, fir, elm] = ["alder", "birch", "fir", "elm"].map(|name| with_a_chat(&mut world, &signals, name));
    let cedar = with_a_chat(&mut world, &depot, "cedar");
    world.workspace_mut(&fir).status = WorkspaceStatus::Archived;
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    to_home(&mut ui);
    ui.input("r");
    ui.click("home-repos");
    ui.click_menu_item("signals");
    ui.click("home-archived");
    ui.click_menu_item("Showing all");
    ui.click("home-sort");
    ui.click_menu_item("Name");
    ui.click(home_row(&birch));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&birch) && !ui.has("home-page"));

    to_home(&mut ui);

    assert_eq!(order(&mut ui, home_row, &[fir.clone(), birch.clone(), alder.clone()]), [alder, birch, fir]);
    assert!(!ui.has(home_row(&elm)) && !ui.has(home_row(&cedar)));
}

fn opened_for(ui: &mut Ui, open: impl FnOnce(&mut Ui)) -> RepoId {
    open(ui);
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    let repo = ui.cx.read_entity(&ui.dialog(), |dialog, _| dialog.repo().clone());
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    repo
}

#[spec_link::spec(
    "home.md",
    "create-at-the-end-of-the-bar-opens-the-new-workspace-dialog-for-the-project-the-list-shows"
)]
#[spec_link::spec("sidebar.md", "create-opens-the-new-workspace-dialog-for-the-selected-workspace-s-project")]
#[gpui_kit::test]
fn create_opens_the_dialog_for_the_project_home_shows_or_else_the_selected_workspaces(cx: &mut TestAppContext) {
    let mut world = World::default();
    let (signals, depot) = (world.repo("signals"), world.repo("depot"));
    with_a_chat(&mut world, &signals, "ledger");
    // Not in the first project, which Create falls back to with nothing selected.
    let sidings = with_a_chat(&mut world, &depot, "sidings");
    let (_fake, mut ui) = open_on_the_world(cx, world);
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

#[spec_link::spec(
    "home.md",
    "create-at-the-end-of-the-bar-opens-the-new-workspace-dialog-for-the-project-the-list-shows"
)]
#[gpui_kit::test]
fn the_workspace_made_from_home_shows_in_its_place(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let (mut ui, _, _) = open_home(cx, &stack);

    ui.click("home-create");
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    let made = ui.create_workspace();

    assert_eq!(ui.view().selected(), Some(&made));
    assert!(!ui.has("home-page"));
}
