#![cfg(test)]

use gpui_kit::{ScrollDelta, TestAppContext, point, px, size};
use protocol::model::{ProjectId, SessionId, SessionStatus, WorkspaceId};
use test_hub::TestHub;
use test_hub::events::{finished_turn, first_turn, text, user_prompt};

use crate::support::{MORE_THAN_FIT, Ui, project_row, sidebar_row as row, with_a_chat};

fn unread(hub: &TestHub, workspace: &WorkspaceId) -> SessionId {
    let reply = first_turn(user_prompt("Check it."), [text("msg-1", "Done."), finished_turn(4, 0.01)]);
    let chat = hub.chat(workspace, SessionStatus::Idle, reply);
    hub.unread(&chat);
    chat
}

fn fill(hub: &TestHub, project: &ProjectId, name: &str) {
    for i in 0..MORE_THAN_FIT {
        with_a_chat(hub, project, &format!("{name}-{i}"));
    }
}

fn open<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let listed = hub.workspaces().len();
    let mut ui = Ui::open_on(cx, hub);
    ui.wait("the sidebar", |ui| ui.view().visible_workspaces().len() == listed);
    ui
}

#[gpui_kit::test]
fn each_arrow_scrolls_to_the_nearest_unread_workspace_without_opening_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let bottom = hub.workspace(&project, "bottom");
    unread(&hub, &bottom);
    unread(&hub, &bottom);
    let waiting = hub.workspace(&project, "waiting");
    hub.chat(&waiting, SessionStatus::WaitingApproval, Vec::new());
    let closed = hub.workspace(&project, "closed");
    hub.close(&unread(&hub, &closed), 1);
    fill(&hub, &project, "lower");
    let middle = hub.workspace(&project, "middle");
    unread(&hub, &middle);
    fill(&hub, &project, "upper");
    let top = hub.workspace(&project, "top");
    let reply = unread(&hub, &top);
    let selected = with_a_chat(&hub, &project, "current");
    let mut ui = open(cx, &hub);

    assert!(ui.has(row(&top)));
    assert!(!ui.has("unread-above"));
    assert!(ui.shows_label("unread-below", "2 unread below"));
    ui.click("unread-below");
    assert!(ui.has(row(&middle)));
    assert!(ui.shows_label("unread-above", "1 unread above"));
    assert!(ui.bounds("unread-above").bottom() <= ui.bounds("workspaces-heading").top());
    assert!(ui.shows_label("unread-below", "1 unread below"));
    ui.click("unread-below");
    assert!(ui.has(row(&bottom)));
    assert!(!ui.has("unread-below"));
    assert!(ui.shows_label("unread-above", "2 unread above"));
    ui.click("unread-above");
    assert!(ui.has(row(&middle)));
    assert_eq!(ui.view().selected(), Some(&selected));
    hub.read_reply(&reply);
    ui.wait("the last unread reply above to be read elsewhere", |ui| !ui.has("unread-above"));
    assert!(ui.shows_label("unread-below", "1 unread below"));
}

#[gpui_kit::test]
fn a_collapsed_project_counts_once_per_unread_workspace_and_the_arrow_leaves_it_collapsed(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let first = hub.project("ledger");
    let second = hub.project("signals");
    let one = hub.workspace(&first, "one");
    unread(&hub, &one);
    unread(&hub, &hub.workspace(&first, "two"));
    let waiting = hub.workspace(&first, "waiting");
    hub.chat(&waiting, SessionStatus::WaitingApproval, Vec::new());
    with_a_chat(&hub, &first, "current");
    fill(&hub, &second, "more");
    let mut ui = open(cx, &hub);
    ui.click(project_row(&first));
    assert!(!ui.has("unread-above") && !ui.has("unread-below"));

    ui.scroll("workspaces-list", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));

    assert!(ui.shows_label("unread-above", "2 unread above"));
    ui.click("unread-above");
    assert!(ui.has(project_row(&first)));
    assert!(!ui.has(row(&one)));
    assert!(!ui.has("unread-above") && !ui.has("unread-below"));
    ui.click(project_row(&first));
    assert!(ui.has(row(&one)));
}

#[gpui_kit::test]
fn an_arrow_tracks_the_middle_of_a_partly_visible_row_and_goes_when_the_list_fits(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    fill(&hub, &project, "more");
    let workspace = hub.workspace(&project, "unread");
    unread(&hub, &workspace);
    with_a_chat(&hub, &project, "current");
    let mut ui = open(cx, &hub);
    let center = ui.bounds(row(&workspace)).center().y - ui.bounds("workspaces-list").top();

    ui.scroll("workspaces-list", ScrollDelta::Pixels(point(px(0.0), px(4.0) - center)));
    assert!(!ui.has("unread-above"));
    ui.scroll("workspaces-list", ScrollDelta::Pixels(point(px(0.0), px(-8.0))));
    assert!(ui.has(row(&workspace)), "the bottom of the row still shows");
    assert!(ui.shows_label("unread-above", "1 unread above"));

    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(1700.0)));
    assert!(!ui.has("unread-above") && !ui.has("unread-below"));
    assert!(ui.has(row(&workspace)));
}

#[gpui_kit::test]
fn arrows_count_only_unread_rows_that_match_the_filter_and_never_count_a_pin_twice(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let first = hub.project("signals");
    let other = hub.project("stations");
    let pinned = hub.workspace(&first, "routes");
    unread(&hub, &pinned);
    unread(&hub, &pinned);
    let hidden = hub.workspace(&other, "fares");
    unread(&hub, &hidden);
    fill(&hub, &other, "extra");
    let mut ui = open(cx, &hub);
    ui.right_click(row(&pinned));
    ui.click_menu_item("Pin workspace");
    ui.wait("the pin", |ui| ui.has("group-Pinned"));
    ui.pick_item("sort-workspaces", "Status");
    assert!(ui.shows_label("unread-below", "1 unread below"));
    ui.click("filter-projects");
    ui.input("signals");
    ui.press("enter");
    assert!(!ui.has("unread-below"));
    assert!(ui.has(row(&pinned)));
    ui.click("clear-project-filter");
    ui.scroll(row(&pinned), ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(ui.shows_label("unread-above", "1 unread above"));
}
