#![cfg(test)]

use std::path::Path;
use std::time::Duration;

use desktop::app::AppView;
use gpui_kit::{
    AppContext as _, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    TestAppContext, point, px, size,
};
use protocol::model::{ProjectId, WorkspaceId};
use test_hub::TestHub;

use crate::support::{MORE_THAN_FIT, Ui, project_row, sidebar_row as row, top, two_projects_hub, with_a_chat};

fn drag(ui: &mut Ui, from: ElementId, to: ElementId) {
    let (from, to) = (ui.bounds(from).center(), ui.bounds(to).center());
    ui.drag(from, to);
}

fn press(ui: &mut Ui, at: Point<Pixels>) {
    ui.send(MouseDownEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() });
}

fn hold_at(ui: &mut Ui, to: Point<Pixels>) {
    ui.send(MouseMoveEvent { position: to, pressed_button: Some(MouseButton::Left), ..Default::default() });
}

fn let_go(ui: &mut Ui, at: Point<Pixels>) {
    ui.send(MouseUpEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() });
}

fn saved_order(settings: &Path) -> Vec<String> {
    let saved = std::fs::read_to_string(settings).unwrap_or_default();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap_or_default();
    let order = saved["project_order"].as_array().cloned().unwrap_or_default();
    order.iter().map(|id| id.as_str().unwrap().to_string()).collect()
}

fn two_projects(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, [ProjectId; 2], [WorkspaceId; 4]) {
    let (hub, projects, four) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("every workspace", |ui| ui.view().visible_workspaces().len() == 4);
    (hub, ui, projects, four)
}

/// How much shorter [`one_long`] makes the window, so the sidebar's list is some 440 points tall rather than 660.
const SHORTER: Pixels = px(220.0);

/// The long project is over twice as tall as what shows of the list, so one held near either end has a long way to
/// scroll.
fn one_long(cx: &mut TestAppContext, long: usize) -> (TestHub, Ui<'_>, [ProjectId; 2], [WorkspaceId; 4], WorkspaceId) {
    let (hub, projects, four) = two_projects_hub();
    let made = Vec::from_fn(MORE_THAN_FIT, |i| with_a_chat(&hub, &projects[long], &format!("more-{i}")));
    let mut ui = Ui::open_on(cx, &hub);
    let was = ui.cx.update_window(ui.handle, |_, window, _| window.bounds().size).unwrap();
    ui.cx.simulate_window_resize(ui.handle, size(was.width, was.height - SHORTER));
    ui.wait("every workspace", |ui| ui.view().visible_workspaces().len() == MORE_THAN_FIT + 4);
    (hub, ui, projects, four, made.last().unwrap().clone())
}

#[gpui_kit::test]
fn a_project_dragged_past_the_others_middle_moves_with_its_workspaces_and_one_dragged_less_changes_nothing(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, [first, second], [upper, _, third, last]) = two_projects(cx);
    let was = top(&mut ui, project_row(&second));

    drag(&mut ui, project_row(&first), row(&upper));

    assert_eq!(top(&mut ui, project_row(&second)), was, "dragged within its own project, it's where it was");
    assert!(ui.has(row(&upper)), "dragged within its own project: a drag isn't a press, so it isn't collapsed");
    assert!(
        ui.cx.read(AppView::saved_project_order).is_empty(),
        "dragged within its own project: nor is an order saved"
    );
    ui.click(project_row(&first));
    assert!(!ui.has(row(&upper)), "dragged within its own project: a press collapses it, as before");
    ui.click(project_row(&first));
    assert!(ui.has(row(&upper)), "dragged within its own project: and another brings it back");

    // Past the middle of the second project, which is among its workspaces.
    drag(&mut ui, project_row(&first), row(&last));

    assert!(
        top(&mut ui, project_row(&second)) < top(&mut ui, project_row(&first)),
        "dragged past: it's after the other"
    );
    assert!(top(&mut ui, row(&third)) < top(&mut ui, row(&upper)), "dragged past: with its workspaces under it");
    let saved = [second.to_string(), first.to_string()];
    let settings = ui.settings_file();
    ui.wait("the order the drag past left to be saved", |_| saved_order(&settings) == saved);
    ui.click(row(&last));
    ui.press("alt-secondary-down");
    assert_eq!(ui.view().selected(), Some(&upper), "dragged past: and the keys go in the order shown");
    drag(&mut ui, project_row(&first), project_row(&second));
    assert!(top(&mut ui, project_row(&first)) < top(&mut ui, project_row(&second)), "dragged back: where it was");
}

#[gpui_kit::test]
fn a_dragged_projects_row_and_workspaces_follow_the_pointer_as_one_and_slide_to_its_place_once_let_go(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, [first, second], [upper, lower, _, last]) = two_projects(cx);
    let (row_was, upper_was, lower_was) =
        (top(&mut ui, project_row(&first)), top(&mut ui, row(&upper)), top(&mut ui, row(&lower)));
    // Its place after the other is as far up from where the list ends as its lines reach.
    let place = ui.bounds(row(&last)).bottom() - (ui.bounds(row(&lower)).bottom() - row_was);
    ui.allow_motion();
    let from = ui.bounds(project_row(&first)).center();
    press(&mut ui, from);

    // The drag starts once the pointer has moved a little way, and the row follows it from there, so it doesn't jump.
    // Then down past the middle of the other project, which is 58px below where this one's row starts without it.
    let started = from + point(px(0.0), px(10.0));
    hold_at(&mut ui, started);
    hold_at(&mut ui, started + point(px(0.0), px(60.0)));

    assert_eq!(top(&mut ui, project_row(&first)), row_was + px(60.0), "its row is where the pointer has it");
    assert_eq!(top(&mut ui, row(&upper)), upper_was + px(60.0), "and its workspaces go with it");
    assert_eq!(top(&mut ui, row(&lower)), lower_was + px(60.0));
    ui.settle(look::motion::PANEL / 4);
    assert_eq!(top(&mut ui, project_row(&second)), row_was, "the other has slid up into its place");
    assert_eq!(top(&mut ui, project_row(&first)), row_was + px(60.0), "while it stays with the pointer");
    assert!(ui.view().dragging_a_project());

    let_go(&mut ui, started + point(px(0.0), px(60.0)));

    assert_eq!(top(&mut ui, project_row(&first)), row_was + px(60.0), "let go, it starts from where it was left");
    ui.play(look::motion::PANEL / 2);
    let halfway = top(&mut ui, project_row(&first));
    assert!(row_was + px(60.0) < halfway && halfway < place, "{halfway:?} isn't on its way to {place:?}");
    ui.settle(look::motion::PANEL / 4);
    assert_eq!(top(&mut ui, project_row(&first)), place, "and comes to rest there");
    assert_eq!(top(&mut ui, row(&upper)) - place, upper_was - row_was, "with its workspaces under it");
    assert!(!ui.view().dragging_a_project(), "and once it's there, it's no longer over the others");
    assert!(ui.has(row(&upper)), "a drag isn't a press, so it isn't collapsed");
}

#[gpui_kit::test]
fn a_project_held_near_the_bottom_of_the_list_scrolls_it_on_as_far_as_its_end(cx: &mut TestAppContext) {
    let (_hub, mut ui, [first, second], [_, lower, .., last_of_all], _) = one_long(cx, 1);
    assert!(!ui.has(row(&last_of_all)), "the second project's last workspace is below the window");
    let (area, from) = (ui.bounds("workspaces-list"), ui.bounds(project_row(&first)).center());
    press(&mut ui, from);
    hold_at(&mut ui, from + point(px(0.0), px(10.0)));

    let near_the_bottom = point(from.x, area.bottom() - px(8.0));
    hold_at(&mut ui, near_the_bottom);

    let was = top(&mut ui, project_row(&second));
    ui.play(Duration::from_millis(50));
    ui.play(Duration::from_millis(50));
    let scrolled = top(&mut ui, project_row(&second));
    assert!(scrolled < was, "the list has scrolled up under it, {scrolled:?} from {was:?}");
    ui.settle(Duration::from_millis(50));
    assert!(ui.has(row(&last_of_all)), "as far as its end");
    assert!(top(&mut ui, row(&last_of_all)) < top(&mut ui, project_row(&first)), "and it has gone past the second");
    let end = ui.bounds(row(&lower)).bottom();
    assert_eq!(end, area.bottom(), "where it goes no further than the end of the projects, which is in sight");
    let_go(&mut ui, near_the_bottom);
    let saved = [second.to_string(), first.to_string()];
    let settings = ui.settings_file();
    ui.wait("the order to be saved", |_| saved_order(&settings) == saved);
}

#[gpui_kit::test]
fn a_project_held_near_the_top_of_the_list_scrolls_it_back_as_far_as_its_top(cx: &mut TestAppContext) {
    let (_hub, mut ui, [first, second], [_, lower, ..], newest) = one_long(cx, 0);
    let first_was = top(&mut ui, project_row(&first));
    ui.scroll(row(&newest), ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(!ui.has(project_row(&first)), "the first project's row is above the window");
    let (area, from) = (ui.bounds("workspaces-list"), ui.bounds(project_row(&second)).center());
    press(&mut ui, from);
    hold_at(&mut ui, from - point(px(0.0), px(10.0)));

    let near_the_top = point(from.x, area.top() + px(8.0));
    hold_at(&mut ui, near_the_top);

    // The first project's last workspace, just above it.
    let was = top(&mut ui, row(&lower));
    ui.play(Duration::from_millis(50));
    ui.play(Duration::from_millis(50));
    let scrolled = top(&mut ui, row(&lower));
    assert!(scrolled > was, "the list has scrolled down under it, {scrolled:?} from {was:?}");
    ui.settle(Duration::from_millis(50));
    assert_eq!(top(&mut ui, project_row(&second)), first_was, "as far as its top, and the first project's place");
    assert!(top(&mut ui, project_row(&second)) < top(&mut ui, project_row(&first)), "which it has gone past");
    let_go(&mut ui, near_the_top);
    let saved = [second.to_string(), first.to_string()];
    let settings = ui.settings_file();
    ui.wait("the order to be saved", |_| saved_order(&settings) == saved);
}

#[gpui_kit::test]
fn a_project_held_past_the_top_of_the_list_is_on_its_surface_with_its_row_out_of_sight(cx: &mut TestAppContext) {
    let (_hub, mut ui, [_, second], [.., third, _], newest) = one_long(cx, 0);
    ui.scroll(row(&newest), ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    let (area, from) = (ui.bounds("workspaces-list"), ui.bounds(project_row(&second)).center());
    press(&mut ui, from);
    hold_at(&mut ui, from - point(px(0.0), px(10.0)));
    assert!(ui.has("dragged-project"), "it's on its surface");

    hold_at(&mut ui, point(from.x, area.top() - px(40.0)));

    assert!(!ui.has(project_row(&second)), "its row is above what's in sight");
    assert!(ui.has(row(&third)), "and its first workspace isn't");
    assert!(ui.has("dragged-project"), "which is still on its surface");
}

/// The kit ends a drag as the button comes up, and the app draws the frame after. That frame lets go of the project
/// before anything else, so the list doesn't scroll on once more, by however long that frame took to come.
#[gpui_kit::test]
fn a_project_let_go_while_the_list_scrolls_on_under_it_stays_where_it_was_let_go(cx: &mut TestAppContext) {
    let (_hub, mut ui, [first, second], _, newest) = one_long(cx, 1);
    let (area, from) = (ui.bounds("workspaces-list"), ui.bounds(project_row(&first)).center());
    press(&mut ui, from);
    hold_at(&mut ui, from + point(px(0.0), px(10.0)));
    let near_the_bottom = point(from.x, area.bottom() - px(8.0));
    hold_at(&mut ui, near_the_bottom);
    ui.play(Duration::from_millis(50));
    ui.play(Duration::from_millis(50));
    let scrolled = top(&mut ui, row(&newest));

    ui.cx.executor().advance_clock(Duration::from_millis(50));
    let_go(&mut ui, near_the_bottom);

    assert_eq!(top(&mut ui, row(&newest)), scrolled, "the list scrolls no further once it's let go");
    ui.settle(look::motion::PANEL / 4);
    assert_eq!(top(&mut ui, row(&newest)), scrolled, "nor after");
    ui.scroll(row(&newest), ScrollDelta::Pixels(point(px(0.0), px(10_000.0))));
    assert!(top(&mut ui, project_row(&first)) < top(&mut ui, project_row(&second)), "it hadn't got past the other");
}

#[gpui_kit::test]
fn a_workspace_held_near_the_bottom_of_the_list_scrolls_it_on_as_a_project_does(cx: &mut TestAppContext) {
    let (_hub, mut ui, _, [first, ..], newest) = one_long(cx, 1);
    ui.pick_item("sort-workspaces", "Oldest first");
    ui.pick_item("sort-workspaces", "My sections");
    assert!(!ui.has(row(&newest)), "the end of the list is below the window");
    let controls = ui.bounds("workspaces-heading");
    let (area, from) = (ui.bounds("workspaces-list"), ui.bounds(row(&first)).center());
    press(&mut ui, from);
    hold_at(&mut ui, from + point(px(0.0), px(10.0)));

    let near_the_bottom = point(from.x, area.bottom() - px(8.0));
    hold_at(&mut ui, near_the_bottom);
    ui.play(Duration::from_millis(50));
    ui.settle(Duration::from_millis(50));

    assert!(ui.has(row(&newest)) && !ui.has(row(&first)), "as far as its end");
    assert_eq!(ui.bounds("group-Pinned"), controls, "the first pin target stays above the scrolling list");
    let_go(&mut ui, near_the_bottom);
    assert_eq!(ui.bounds("workspaces-heading"), controls);
    let was = top(&mut ui, row(&newest));
    ui.play(Duration::from_millis(50));
    assert_eq!(top(&mut ui, row(&newest)), was, "it stops once let go");
}

#[gpui_kit::test]
fn a_section_and_its_rows_follow_the_pointer_and_only_the_drop_changes_the_hub(cx: &mut TestAppContext) {
    let (hub, mut ui, _, [first, second, other, _]) = two_projects(cx);
    ui.pick_item("sort-workspaces", "My sections");
    for name in ["Routes", "Tickets"] {
        ui.pick_item("sidebar-add", "Add section");
        ui.input(name);
        ui.click("section-confirm");
        ui.wait("the new heading", |ui| !ui.labelled(name).is_empty());
    }
    let routes = ui.labelled("Routes")[0].path().last().unwrap().clone();
    let tickets = ui.labelled("Tickets")[0].path().last().unwrap().clone();
    for id in [&first, &other] {
        drag(&mut ui, row(id), routes.clone());
        ui.wait("a member of Routes", |ui| top(ui, row(id)) < top(ui, tickets.clone()));
    }
    drag(&mut ui, row(&second), tickets.clone());
    let unsorted = ElementId::Name("group-Unsorted".into());
    ui.wait("a member of Tickets", |ui| top(ui, row(&second)) < top(ui, unsorted.clone()));
    let edits = hub.asked().count("Sidebar.edit");
    let start = top(&mut ui, routes.clone());
    let member = top(&mut ui, row(&first));
    let other_member = top(&mut ui, row(&other));
    let end = top(&mut ui, unsorted.clone());
    let from = ui.bounds(routes.clone()).center();
    ui.allow_motion();
    press(&mut ui, from);
    let grip = from + point(px(0.0), px(10.0));
    hold_at(&mut ui, grip);
    let past = grip + point(px(0.0), px(52.0));
    hold_at(&mut ui, past);
    ui.settle(look::motion::PANEL / 4);

    assert_eq!(top(&mut ui, routes.clone()), start + px(52.0));
    assert_eq!(top(&mut ui, row(&first)), member + px(52.0));
    assert_eq!(top(&mut ui, row(&other)), other_member + px(52.0));
    assert_eq!(top(&mut ui, tickets.clone()), start);
    assert_eq!(top(&mut ui, unsorted.clone()), end);
    assert_eq!(hub.asked().count("Sidebar.edit"), edits);

    let_go(&mut ui, past);
    assert_eq!(top(&mut ui, routes.clone()), start + px(52.0));
    ui.wait("the hub to receive the reorder", |_| hub.asked().count("Sidebar.edit") == edits + 1);
    ui.settle(look::motion::PANEL / 4);
    ui.wait("the section to land", |ui| top(ui, row(&second)) < top(ui, routes.clone()));
    assert_eq!(top(&mut ui, unsorted), end);
    assert_eq!(top(&mut ui, row(&first)) - top(&mut ui, routes), member - start);
    assert!(ui.cx.read(AppView::saved_project_order).is_empty());
}

#[gpui_kit::test]
fn a_drag_reveals_the_first_pin_and_its_empty_return_group_in_a_filtered_list(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let ledger = hub.project("ledger");
    let only = with_a_chat(&hub, &ledger, "refunds");
    let other = with_a_chat(&hub, &hub.project("signals"), "station");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(row(&other)));
    ui.right_click(row(&other));
    ui.click_menu_item("Pin workspace");
    ui.wait("a pin in signals", |ui| ui.has("group-Pinned"));
    ui.click("filter-projects");
    ui.input("ledger");
    ui.press("enter");
    assert!(!ui.has("group-Pinned"));

    let start = |ui: &mut Ui| {
        let from = ui.bounds(row(&only)).center();
        press(ui, from);
        hold_at(ui, from + point(px(10.0), px(0.0)));
    };
    let finish = |ui: &mut Ui, target: &'static str| {
        let to = ui.bounds(target).center();
        hold_at(ui, to);
        let_go(ui, to);
    };
    let was = top(&mut ui, row(&only));
    start(&mut ui);
    assert!(ui.has("group-Pinned"));
    assert_eq!(top(&mut ui, row(&only)), was);
    finish(&mut ui, "search");
    assert!(!ui.has("group-Pinned"));

    for (layout, group) in
        [("Project", "group-Other workspaces"), ("Status", "group-Idle"), ("Activity date", "group-Today")]
    {
        ui.pick_item("sort-workspaces", layout);
        start(&mut ui);
        finish(&mut ui, "group-Pinned");
        ui.wait("pinned after release", |ui| ui.has("group-Pinned") && ui.has("sort-workspaces"));
        assert!(!ui.has(group));
        start(&mut ui);
        finish(&mut ui, group);
        ui.wait("no visible pins", |ui| !ui.has("group-Pinned"));
        assert!(!ui.has(row(&other)));
    }
    ui.click("clear-project-filter");
    assert!(ui.has("group-Pinned") && ui.has(row(&other)));
}
