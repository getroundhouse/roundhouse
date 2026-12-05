//! Home's list is drawn by `desktop::reorder`, whose rules its unit tests pin and `sidebar_order.rs` shows through the
//! sidebar, so here one walk shows Home wired to each, and a search, which only Home has.

#![cfg(test)]

use std::time::Duration;

use client_core::fake_hub::World;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::WorkspaceId;

use crate::support::{
    FakeHub, Ui, home_row, open_on_the_world, order, sidebar_row, three_workspaces_on_a_fake_hub, top, with_a_chat,
    worked_in,
};

/// Made in the order they're returned, each with its chat.
fn home_over_three(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, [WorkspaceId; 3]) {
    let (fake, mut ui, workspaces) = three_workspaces_on_a_fake_hub(cx);
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    (fake, ui, workspaces)
}

#[spec_link::spec(
    "home.md",
    "the-list-s-order-holds-still-while-you-use-it-and-its-rows-slide-as-it-changes-as-the-sidebar-s-do"
)]
#[gpui_kit::test]
fn homes_order_holds_for_the_pointer_slides_as_it_changes_and_is_in_place_at_once_after_settings_or_a_workspace(
    cx: &mut TestAppContext,
) {
    let (_fake, mut ui, [first, second, third]) = home_over_three(cx);
    let made = [first.clone(), second.clone(), third.clone()];

    held_for_the_pointer(&mut ui, &made, &second);
    slid(&mut ui, &made, &third);
    in_place_after_settings(&mut ui, &made, &first);
    in_place_after_a_workspace(&mut ui, &made, &second);
}

fn held_for_the_pointer(ui: &mut Ui, made: &[WorkspaceId; 3], workspace: &WorkspaceId) {
    let [first, second, third] = made.clone();
    ui.hover(home_row(&first));

    worked_in(ui, workspace);
    // With nothing typed into, so the search's cursor doesn't blink and draw the window again meanwhile.
    ui.cx.update_window(ui.handle, |_, window, cx| window.blur(cx)).unwrap();
    ui.frame();

    let held = [third.clone(), second.clone(), first.clone()];
    assert_eq!(order(ui, home_row, made), held, "the pointer holds it, so it can't move from a click");
    let sorted = [second, third, first];
    assert_eq!(order(ui, sidebar_row, made), sorted, "the sidebar's order, which the pointer isn't on, doesn't hold");
    let a_moment = Duration::from_millis(100);
    ui.cx.executor().advance_clock(desktop::ORDER_HOLDS_FOR.checked_sub(a_moment).unwrap());
    ui.frame();
    assert_eq!(order(ui, home_row, made), held, "the pointer holds it, not quite rested yet");
    ui.cx.executor().advance_clock(a_moment);
    ui.frame();
    assert_eq!(order(ui, home_row, made), sorted, "the pointer has rested, though it's still there");
}

fn slid(ui: &mut Ui, made: &[WorkspaceId; 3], workspace: &WorkspaceId) {
    let [first, second, third] = made.clone();
    let (was, goes) = (top(ui, home_row(&third)), top(ui, home_row(&second)));
    assert!(goes < was, "the one last worked in is at the top: {goes:?}, {was:?}");
    ui.allow_motion();

    worked_in(ui, workspace);

    assert_eq!(top(ui, home_row(&third)), was, "the row slides from where it was, since no time has passed");
    ui.play(look::motion::PANEL / 2);
    let halfway = top(ui, home_row(&third));
    assert!(goes < halfway && halfway < was, "the row sliding, at {halfway:?}, isn't between {goes:?} and {was:?}");
    ui.play(look::motion::PANEL);
    assert_eq!(top(ui, home_row(&third)), goes, "the row slid to the top");
    assert_eq!(ui.play(look::motion::PANEL), 0, "and nothing asks for another frame once the row has slid");
    assert_eq!(order(ui, home_row, made), [third, second, first], "the order the row slid into");
}

fn in_place_after_settings(ui: &mut Ui, made: &[WorkspaceId; 3], workspace: &WorkspaceId) {
    let [first, second, third] = made.clone();
    let goes = top(ui, home_row(&third));
    ui.hover(home_row(&first));
    // From the menu bar, since a key would end the hold by itself.
    ui.cx.update(|cx| cx.dispatch_action(&desktop::OpenSettings));
    ui.frame();

    worked_in(ui, workspace);
    ui.press("escape");

    assert_eq!(top(ui, home_row(&first)), goes, "after Settings, rather than sliding from where it was before them");
    let shown = order(ui, home_row, made);
    assert_eq!(shown, [first, third, second], "after Settings, since Home has heard nothing of the pointer since");
}

fn in_place_after_a_workspace(ui: &mut Ui, made: &[WorkspaceId; 3], workspace: &WorkspaceId) {
    let [first, second, third] = made.clone();
    let goes = top(ui, home_row(&first));
    ui.click(home_row(&third));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&third) && !ui.has("home-page"));

    worked_in(ui, workspace);
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));

    assert_eq!(top(ui, home_row(&second)), goes, "rather than sliding from where it was when Home last showed");
    assert_eq!(order(ui, home_row, made), [second, first, third]);
}

#[spec_link::spec(
    "home.md",
    "the-list-s-order-holds-still-while-you-use-it-and-its-rows-slide-as-it-changes-as-the-sidebar-s-do"
)]
#[gpui_kit::test]
fn typing_a_search_lists_the_workspaces_in_their_new_order_at_once_though_the_pointer_was_holding_it(
    cx: &mut TestAppContext,
) {
    let (_fake, mut ui, [first, second, third]) = home_over_three(cx);
    ui.hover(home_row(&first));
    worked_in(&mut ui, &second);
    let made = [first.clone(), second.clone(), third.clone()];
    assert_eq!(order(&mut ui, home_row, &made), [third.clone(), second.clone(), first.clone()], "held");

    // Matches `second` and `third`, and not `first`.
    ui.input("d");

    assert_eq!(order(&mut ui, home_row, &[third.clone(), second.clone()]), [second, third]);
    assert!(!ui.has(home_row(&first)));
}

/// A search asks nothing of a hub, so a fake one will do.
#[spec_link::spec(
    "home.md",
    "the-list-s-order-holds-still-while-you-use-it-and-its-rows-slide-as-it-changes-as-the-sidebar-s-do"
)]
#[gpui_kit::test]
fn the_rows_a_search_keeps_are_in_their_places_at_once_rather_than_sliding_there(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let first = with_a_chat(&mut world, &repo, "ledger");
    for name in ["points", "sidings"] {
        with_a_chat(&mut world, &repo, name);
    }
    let (_hub, mut ui) = open_on_the_world(cx, world);
    ui.wait("a workspace", |ui| ui.pane().is_some());
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let was = top(&mut ui, home_row(&first));
    let branch = ui.view().records().workspaces().iter().find(|w| w.id == first).unwrap().branch.clone();
    ui.allow_motion();

    ui.input(branch.as_str());

    let at_once = top(&mut ui, home_row(&first));
    ui.play(look::motion::PANEL);
    let at_rest = top(&mut ui, home_row(&first));
    assert!(at_rest < was, "the oldest, at the bottom, is the only one left, at the top: {at_rest:?}, {was:?}");
    assert_eq!(at_once, at_rest);
}
