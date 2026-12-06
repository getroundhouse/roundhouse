#![cfg(test)]

use client_core::fake_hub::World;
use desktop::busy::Busy;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, MouseButton, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::model::{WorkspaceId, WorkspaceStatus};

use crate::support::{
    Held, MORE_THAN_FIT, OFF_THE_ROWS, Stack, Ui, archive_button, home_row, open_on_the_world, pencil,
    sidebar_row as row, two_on_a_fake_hub, with_a_chat,
};

fn archived(ui: &Ui, id: &WorkspaceId) -> bool {
    let listed = ui.view().records().workspaces().iter().any(|w| &w.id == id && w.status == WorkspaceStatus::Archived);
    listed && ui.view().busy == Busy::Free
}

#[gpui_kit::test]
fn a_long_list_draws_only_the_workspaces_on_screen_and_scrolls_to_the_rest(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let made = Vec::from_fn(MORE_THAN_FIT, |i| with_a_chat(&mut world, &repo, &format!("more-{i}")));
    let (_fake, mut ui) = open_on_the_world(cx, world);
    // Each was worked in as it was made, so the sidebar lists the newest first.
    let (first, last) = (row(&made[MORE_THAN_FIT - 1]), row(&made[0]));

    assert!(ui.has(first.clone()));
    assert!(!ui.has(last.clone()), "a row below the bottom isn't drawn");

    // Over a row, since the kit's test window only finds what it records, and the list itself isn't.
    ui.scroll(first.clone(), ScrollDelta::Pixels(point(px(0.), px(-10_000.))));

    assert!(ui.has(last), "scrolling reaches the last row");
    assert!(!ui.has(first), "a row above the top isn't drawn");
}

#[spec_link::spec(
    "home.md",
    "archived-workspaces-are-listed-on-home-and-nowhere-else-once-you-choose-to-show-them-and-clicking-one-brings-it-back"
)]
#[spec_link::spec("sidebar/archiving.md", "pointing-at-a-workspace-s-row-shows-a-button-that-archives-it")]
#[spec_link::spec("sidebar/archiving.md", "right-clicking-a-workspace-s-row-opens-a-menu-that-ends-with-archive")]
#[spec_link::spec(
    "sidebar/archiving.md",
    "a-workspace-being-archived-says-archiving-at-its-row-s-right-end-in-place-of-its-button"
)]
#[spec_link::spec(
    "sidebar/archiving.md",
    "once-the-workspace-showing-has-been-archived-the-window-shows-the-first-workspace-of-its-project"
)]
#[gpui_kit::test]
fn a_rows_archive_button_shows_under_the_pointer_and_archives_it_without_opening_it_as_its_menu_does(
    cx: &mut TestAppContext,
) {
    let stack = Stack::new();
    let held = Held::archive(&stack);
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let (going, showing) = (ui.new_workspace(), ui.new_workspace());
    ui.hover("send");
    assert!(!ui.visible(archive_button(&going)), "the pointer is elsewhere");
    assert!(!ui.visible(archive_button(&showing)), "not even the workspace showing has one");
    ui.hover(row(&going));
    assert!(ui.visible(archive_button(&going)), "the pointer is over its row");
    assert!(!ui.visible(archive_button(&showing)), "only the row under the pointer has one");

    ui.click(archive_button(&going));

    ui.wait("it to start archiving", |_| held.runs() == 1);
    // Held open, so nothing that comes once it's archived has moved the selection yet.
    assert_eq!(ui.view().selected(), Some(&showing), "pressing it doesn't also open the workspace");
    ui.hover("send");
    // The row says so from the record, which comes on the feed apart from the script, so it's waited for.
    ui.wait("its row to say so, wherever the pointer is", |ui| ui.shows_label(&format!("doing-{going}"), "Archiving…"));
    assert!(!ui.has(SharedString::from(format!("doing-{showing}"))), "the workspace showing isn't going");
    held.release();
    ui.wait("it to be archived", |ui| archived(ui, &going));
    assert!(!ui.has(row(&going)), "it leaves the list");
    assert_eq!(ui.view().selected(), Some(&showing), "archiving one that isn't showing leaves the one showing");

    ui.right_click(row(&showing));
    ui.click_menu_item("Archive");

    ui.wait("the one showing to be archived by its menu", |ui| archived(ui, &showing));
    assert!(!ui.has(row(&showing)), "it leaves the list, and only Home shows it");
}

#[spec_link::spec(
    "sidebar/archiving.md",
    "a-workspace-being-archived-says-archiving-at-its-row-s-right-end-in-place-of-its-button"
)]
#[spec_link::spec(
    "sidebar/archiving.md",
    "while-the-app-is-making-archiving-or-restoring-a-workspace-it-won-t-start-making-archiving-or-restoring-another-until-that-s-done"
)]
#[gpui_kit::test]
fn a_workspace_being_archived_from_elsewhere_says_so_here_and_another_can_still_be_archived(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let [going, other] = ["ledger", "points"].map(|name| with_a_chat(&mut world, &repo, name));
    world.workspace_mut(&going).status = WorkspaceStatus::Archiving;

    let (_fake, mut ui) = open_on_the_world(cx, world);

    ui.wait("its row to say so", |ui| ui.shows_label(&format!("doing-{going}"), "Archiving…"));
    assert_eq!(ui.view().busy, Busy::Free, "this app asked for nothing");
    ui.hover(row(&going));
    assert!(!ui.has(archive_button(&going)), "it has no button to archive it again");
    ui.hover(row(&other));
    assert!(ui.on(archive_button(&other)), "so it can archive another");
}

/// A quick press is made as the pointer comes to rest, so it moves while the button is down.
#[spec_link::spec("sidebar/archiving.md", "pointing-at-a-workspace-s-row-shows-a-button-that-archives-it")]
#[gpui_kit::test]
fn a_rows_archive_button_stays_under_a_press_while_the_pointer_moves(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let held = Held::archive(&stack);
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let (going, showing) = (ui.new_workspace(), ui.new_workspace());
    ui.hover(row(&going));
    let button = archive_button(&going);

    let (drawn, at) = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            let at = window.find(button.clone()).bounds().center();
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            let at = at + point(px(1.), px(0.));
            window.pointer_move(at, Some(MouseButton::Left), cx);
            (window.try_find(button.clone()).is_some(), at)
        })
        .unwrap();

    assert!(drawn, "the button is still there while it's held");

    ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_up(at, MouseButton::Left, cx)).unwrap();

    ui.wait("it to start archiving", |_| held.runs() == 1);
    assert_eq!(ui.view().selected(), Some(&showing), "letting go doesn't open the workspace instead");
    held.release();
    ui.wait("it to be archived", |ui| archived(ui, &going));
}

/// A press on the row moves as it's made too, and the row then says the pointer has left, though it hasn't.
#[spec_link::spec("sidebar/archiving.md", "pointing-at-a-workspace-s-row-shows-a-button-that-archives-it")]
#[gpui_kit::test]
fn a_rows_archive_button_stays_while_the_row_is_pressed_and_goes_if_its_let_go_elsewhere(cx: &mut TestAppContext) {
    let (_fake, mut ui, [pressed, showing]) = two_on_a_fake_hub(cx);
    ui.show_from_its_row(&showing);
    let button = archive_button(&pressed);
    ui.hover(row(&pressed));
    let on_row = ui.bounds(row(&pressed)).center();
    let held = Some(MouseButton::Left);
    let press_and_move = |ui: &mut Ui| {
        ui.cx
            .update_window(ui.handle, |_, window, cx| {
                window.pointer_down(on_row, MouseButton::Left, cx);
                window.pointer_move(on_row + point(px(1.), px(0.)), held, cx);
            })
            .unwrap();
    };

    press_and_move(&mut ui);
    assert!(ui.has(button.clone()), "the button is still there while the row is held");
    let elsewhere = ui.bounds(OFF_THE_ROWS).center();
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.pointer_move(elsewhere, held, cx);
            window.pointer_up(elsewhere, MouseButton::Left, cx);
        })
        .unwrap();
    assert!(!ui.has(button.clone()), "let go off the row, the pointer has left it");
    assert_eq!(ui.view().selected(), Some(&showing), "and that's no click");

    ui.hover(row(&pressed));
    press_and_move(&mut ui);
    let at = on_row + point(px(1.), px(0.));
    ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_up(at, MouseButton::Left, cx)).unwrap();
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&pressed));
    assert!(ui.has(button.clone()), "let go on the row, the pointer is still over it");
    ui.hover(OFF_THE_ROWS);
    assert!(!ui.has(button), "and it goes once the pointer does");
}

#[spec_link::spec(
    "sidebar/rows.md",
    "a-workspace-s-row-shows-a-pencil-while-something-typed-or-attached-in-it-isn-t-sent"
)]
#[gpui_kit::test]
fn a_rows_pencil_goes_once_whats_typed_in_it_is_sent(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let typed_in = ui.new_workspace();
    ui.input("half typed");
    ui.show_home();
    assert!(ui.visible(pencil(&typed_in)), "while it isn't sent");

    ui.show_from_its_row(&typed_in);
    ui.press("enter");

    ui.wait("the prompt to be taken", |ui| ui.composer_text().is_empty());
    // The composer empties as the prompt goes, and a prompt on its way is still unsent, so the pencil stays until the
    // hub has it.
    let (chat, hub) = (ui.active_chat(), ui.view().hub().clone());
    ui.wait("the hub to have the prompt", |_| !hub.is_sending(&chat));
    ui.show_home();
    assert!(!ui.has(pencil(&typed_in)), "sending it leaves nothing unsent");
}

#[spec_link::spec(
    "sidebar/archiving.md",
    "while-the-app-is-making-archiving-or-restoring-a-workspace-it-won-t-start-making-archiving-or-restoring-another-until-that-s-done"
)]
#[spec_link::spec("sidebar/archiving.md", "cmd-shift-a-archives-the-workspace-showing")]
#[spec_link::spec(
    "sidebar/archiving.md",
    "a-workspace-being-archived-says-archiving-at-its-row-s-right-end-in-place-of-its-button"
)]
#[gpui_kit::test]
fn nothing_else_is_archived_or_restored_while_a_workspace_is_being_archived(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_reading_stand_in_github();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    // Made before the script, so archiving it isn't held.
    let earlier = ui.new_workspace();
    stack.client().workspace_archive(&earlier, false).unwrap();
    ui.wait("the earlier one to be archived", |ui| archived(ui, &earlier));
    let held = Held::archive(&stack);
    let other = ui.new_workspace();
    let id = ui.new_workspace();
    // Merged, so the pull request's bar offers Archive too.
    let (branch, at) = ui.push(&id);
    github.pull_requests.set_at(7, hub::GithubPullRequestState::Merged, &branch, &at);
    stack.client().workspace_pull_request(&id).unwrap();
    ui.wait("the pull request's Archive", |ui| ui.shows_label("pull-request-action", "Archive"));

    ui.press("secondary-shift-a");
    ui.wait("it to start archiving", |_| held.runs() == 1);
    assert!(ui.off("pull-request-action"), "the pull request's Archive can't be pressed meanwhile");
    // The record says why, and it comes on the feed apart from the script, so it's waited for.
    ui.wait("the row to say why, in place of its button", |ui| ui.shows_label(&format!("doing-{id}"), "Archiving…"));
    assert!(ui.shows_label("pull-request-action", "Archiving…"), "and the pull request's Archive does too");
    ui.hover(row(&other));
    assert!(ui.off(archive_button(&other)), "another row's can't be pressed either");
    ui.press("secondary-shift-a");
    ui.click("home");
    ui.click("home-archived");
    ui.click_menu_item("Showing all");
    ui.click(home_row(&earlier));
    held.release();

    ui.wait_for_every_call();
    assert_eq!(held.runs(), 1, "the second press didn't archive it again");
    assert_eq!(ui.view().error, None);
    assert!(archived(&ui, &id));
    let workspaces = stack.client().workspace_list(true).unwrap();
    let restored = workspaces.iter().any(|w| w.id == earlier && w.status != WorkspaceStatus::Archived);
    assert!(!restored, "pressing an archived row meanwhile didn't restore it");
}

#[gpui_kit::test]
fn the_workspace_the_selection_falls_back_to_is_followed_at_its_own_level(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let [first, second] = ["ledger", "points"].map(|name| with_a_chat(&mut world, &repo, name));
    let following = world.following.clone();

    let (_fake, mut ui) = open_on_the_world(cx, world);

    ui.wait("a workspace to be selected", |ui| ui.view().selected().is_some());
    let selected = ui.view().selected().cloned().unwrap();
    assert!(selected == first || selected == second, "{selected}");
    let followed = move || following.any(|level| *level == protocol::model::Level::Workspace { id: selected.clone() });
    ui.wait("it to be followed at its own level", |_| followed());
}

#[spec_link::spec(
    "sidebar/archiving.md",
    "while-the-app-is-making-archiving-or-restoring-a-workspace-it-won-t-start-making-archiving-or-restoring-another-until-that-s-done"
)]
#[gpui_kit::test]
fn nothing_is_archived_while_a_workspace_is_being_made(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let id = ui.new_workspace();
    let making = Held::checkout(&stack);
    let before = ui.view().records().workspaces().len();
    ui.press("secondary-n");
    ui.wait("the new-workspace dialog", Ui::has_dialog);
    ui.press("enter");
    ui.wait("it to start making one", |ui| ui.view().busy.creating_in().is_some());
    ui.wait_out_the_dialog_going();

    ui.hover(row(&id));
    assert!(ui.off(archive_button(&id)), "its row's button can't be pressed meanwhile");
    assert_eq!(ui.view().selected(), Some(&id), "so the key goes to it");
    ui.press("secondary-shift-a");
    making.release();

    let made = ui.wait_for_a_new_workspace(before);
    assert_ne!(made, id);
    let status = ui.view().records().workspace(&id).map(|w| w.status);
    assert_eq!(status, Some(WorkspaceStatus::Ready), "the key pressed meanwhile archived nothing");
}
