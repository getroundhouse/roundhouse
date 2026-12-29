#![cfg(test)]

use gpui_kit::{AppContext as _, Pixels, SharedString, TestAppContext, point, px, size};
use protocol::model::{SessionStatus, WorkspaceId};
use test_hub::TestHub;

use crate::support::Ui;

const LEFT_EDGE: &str = "left-sidebar-edge";
const RIGHT_EDGE: &str = "right-sidebar-edge";
/// How wide each sidebar is until it's dragged, as `docs/spec/sidebar.md` says.
const LEFT_USUALLY: Pixels = px(290.0);
const RIGHT_USUALLY: Pixels = px(432.0);

fn with_two_workspaces(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, WorkspaceId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspaces = ["ledger", "points"].map(|name| hub.workspace(&project, name));
    for workspace in &workspaces {
        hub.chat(workspace, SessionStatus::Idle, Vec::new());
    }
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the sidebar of changes", |ui| ui.has(RIGHT_EDGE));
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    (hub, ui, other)
}

fn show(ui: &mut Ui, workspace: &WorkspaceId) {
    ui.click(SharedString::from(format!("workspace-{workspace}")));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(workspace) && ui.has(RIGHT_EDGE));
}

fn window_width(ui: &mut Ui) -> Pixels {
    ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size().width).unwrap()
}

fn left_shown(ui: &mut Ui) -> Pixels {
    ui.bounds(LEFT_EDGE).right()
}

fn right_shown(ui: &mut Ui) -> Pixels {
    window_width(ui) - ui.bounds(RIGHT_EDGE).left()
}

fn drag_edge(ui: &mut Ui, edge: &'static str, to: Pixels) {
    let down = ui.bounds(edge).center().y;
    drag_edge_at(ui, edge, down, to);
}

fn drag_edge_at(ui: &mut Ui, edge: &'static str, down: Pixels, to: Pixels) {
    let from = point(ui.bounds(edge).center().x, down);
    ui.drag(from, point(to, down));
}

/// Too narrow for both sidebars at their usual widths, so the right gives way to 300px and the left to 240px.
fn narrow_the_window(ui: &mut Ui) {
    resize(ui, px(900.0));
}

fn resize(ui: &mut Ui, width: Pixels) {
    ui.cx.simulate_window_resize(ui.handle, size(width, px(800.0)));
    ui.frame();
}

fn slide_on(ui: &mut Ui, part: f32) -> usize {
    ui.play(look::motion::PANEL.mul_f32(part))
}

pub(crate) fn show_an_error(ui: &mut Ui) {
    let view = ui.view.clone();
    ui.cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.error = Some("Couldn't fetch".to_string());
            cx.notify();
        });
    });
    ui.frame();
}

/// The tests run under Reduce Motion, which skips the slide.
#[gpui_kit::test]
fn the_button_beside_the_windows_buttons_hides_the_sidebar_and_shows_it_again(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    assert!(ui.has("sidebar-add") && ui.has(LEFT_EDGE));
    let button = ui.bounds("toggle-sidebar");
    let title = ui.bounds("workspace-title");
    ui.input("half");

    ui.click("toggle-sidebar");

    assert!(!ui.has("sidebar-add") && !ui.has(LEFT_EDGE), "none of the sidebar is drawn");
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed", "the composer still has the keys");
    assert_eq!(ui.bounds("toggle-sidebar"), button, "the button stays where it was");
    let moved = ui.bounds("workspace-title");
    assert!(moved.left() > button.right(), "the header starts after the button: {moved:?}");
    assert!(moved.left() < title.left(), "and the workspace has the sidebar's room: {moved:?}");
    assert_eq!(crate::menus::items(&ui, "View")[0], "Show Sidebar");

    ui.press("secondary-b");

    assert!(ui.has("sidebar-add"), "Cmd-B shows it again");
    assert_eq!(crate::menus::items(&ui, "View")[0], "Hide Sidebar");
    assert_eq!(ui.bounds("workspace-title"), title);
    ui.click("toggle-diff");
    assert!(!ui.has(RIGHT_EDGE), "the sidebar of changes goes at once too");

    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let search = ui.bounds("home-search");
    assert_eq!(search.left(), LEFT_USUALLY + px(16.0), "beside the sidebar, Home starts where a header does");

    ui.click("toggle-sidebar");

    let search = ui.bounds("home-search");
    assert_eq!(search.left(), button.right() + px(16.0), "Home's search starts after the button: {search:?}");
    assert!(ui.has("home-page") && !ui.has("sidebar-add"));
}

/// Each edge is dragged in the strip along the top too, where a press that nothing takes moves the window, which the
/// test window panics at.
#[gpui_kit::test]
fn a_sidebar_is_as_wide_as_its_edge_was_dragged_to_in_every_workspace_and_in_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = with_two_workspaces(cx);
    assert_eq!(left_shown(&mut ui), LEFT_USUALLY);
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY);

    drag_edge(&mut ui, LEFT_EDGE, px(350.0));
    let to = window_width(&mut ui) - px(500.0);
    drag_edge(&mut ui, RIGHT_EDGE, to);

    assert_eq!(left_shown(&mut ui), px(350.0));
    assert_eq!(right_shown(&mut ui), px(500.0));
    assert_eq!(ui.bounds("workspace-title").left(), px(350.0 + 16.0), "the workspace starts where it ends");

    let in_the_strip = px(20.0);
    drag_edge_at(&mut ui, LEFT_EDGE, in_the_strip, px(360.0));
    let to = window_width(&mut ui) - px(510.0);
    drag_edge_at(&mut ui, RIGHT_EDGE, in_the_strip, to);

    let dragged = (px(360.0), px(510.0));
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), dragged, "dragged in the strip along the top");

    ui.click("toggle-sidebar");
    ui.click("toggle-sidebar");
    show(&mut ui, &other);

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), dragged, "hidden, shown again and in another workspace");

    ui.press("secondary-,");

    assert_eq!(ui.bounds("settings-back").right(), px(360.0 - 12.0), "Settings has Back at its top right");
}

#[gpui_kit::test]
fn the_changes_slide_in_after_the_first_prompt_lands(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the project", |ui| ui.view().records().projects().len() == 1);
    ui.open_new_workspace();
    ui.allow_motion();
    ui.input("Find the badges");
    ui.press("enter");
    ui.wait_for_a_new_workspace(0);
    assert!(!ui.has(RIGHT_EDGE), "the chat starts at the width of the preview");
    let before = ui.bounds("composer");
    slide_on(&mut ui, 0.5);
    let part = right_shown(&mut ui);
    assert!(px(0.0) < part && part < RIGHT_USUALLY, "partway open: {part:?}");
    let during = ui.bounds("composer");
    slide_on(&mut ui, 0.5);
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY);
    assert!(before.right() > during.right() && during.right() > ui.bounds("composer").right());
}

#[gpui_kit::test]
fn a_new_workspace_respects_reduce_motion_and_keeps_a_hidden_sidebar_closed(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the project", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY, "already open under Reduce Motion");
    ui.click("toggle-diff");
    ui.allow_motion();
    ui.new_workspace();
    slide_on(&mut ui, 1.0);
    assert!(!ui.has(RIGHT_EDGE), "the second workspace keeps the sidebar hidden");
}

#[gpui_kit::test]
fn a_sidebar_slides_shut_and_whats_beside_it_moves_with_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.allow_motion();
    let button = ui.bounds("toggle-sidebar");

    ui.click("toggle-sidebar");
    ui.click("toggle-diff");

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (LEFT_USUALLY, RIGHT_USUALLY), "each starts where it was");
    assert_eq!(ui.bounds("workspace-title").left(), LEFT_USUALLY + px(16.0));
    slide_on(&mut ui, 0.5);

    let (left, right) = (left_shown(&mut ui), right_shown(&mut ui));
    assert!(px(0.0) < left && left < LEFT_USUALLY, "partway shut: {left:?}");
    assert!(px(0.0) < right && right < RIGHT_USUALLY, "partway shut: {right:?}");
    let tab = ui.bounds("sidebar-tab-changes");
    assert!(tab.right() > window_width(&mut ui), "the rest of it is past the window's edge: {tab:?}");
    let title = ui.bounds("workspace-title").left();
    assert_eq!(title, left.max(button.right()) + px(16.0), "the header starts where the sidebar ends, or the button");
    let across = window_width(&mut ui);
    assert_eq!(ui.bounds("toggle-diff").right(), across - right - px(12.0), "and ends where the other starts");

    slide_on(&mut ui, 0.6);
    assert!(!ui.has(LEFT_EDGE) && !ui.has(RIGHT_EDGE), "shut, they're not drawn");
    assert_eq!(ui.bounds("workspace-title").left(), button.right() + px(16.0));
    // The composer moved with the sidebar, so the frame it arrived on reports where its caret went on the next.
    ui.bring_the_next_frame();
    assert_eq!(slide_on(&mut ui, 0.1), 0, "and nothing asks for another frame");
}

#[gpui_kit::test]
fn a_sidebar_turned_back_partway_slides_from_where_it_had_got_to(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.click("toggle-sidebar");
    ui.allow_motion();

    ui.click("toggle-sidebar");

    assert!(!ui.has(LEFT_EDGE), "none of it shows yet");
    slide_on(&mut ui, 0.5);
    let partway = left_shown(&mut ui);
    assert!(px(0.0) < partway && partway < LEFT_USUALLY, "partway open: {partway:?}");

    ui.click("toggle-sidebar");
    assert_eq!(left_shown(&mut ui), partway);
    ui.settle(look::motion::PANEL);
    assert!(!ui.has(LEFT_EDGE));
}

#[gpui_kit::test]
fn a_workspace_shown_partway_through_a_slide_starts_its_header_where_the_sidebar_is(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = with_two_workspaces(cx);
    let first = ui.view().selected().cloned().unwrap();
    show(&mut ui, &other);
    ui.allow_motion();
    ui.click("toggle-sidebar");
    slide_on(&mut ui, 0.25);

    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, |view, cx| view.select(first, cx)));

    let (left, title) = (left_shown(&mut ui), ui.bounds("workspace-title").left());
    assert!(left > px(102.0), "the sidebar still covers the button: {left:?}");
    assert_eq!(title, left + px(16.0));
}

#[gpui_kit::test]
fn in_a_narrow_window_a_sidebar_leaves_its_room_where_its_not_drawn_and_as_it_slides_away(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    let workspace = ui.view().selected().cloned().unwrap();
    narrow_the_window(&mut ui);
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.0), px(300.0)));

    let switcher = ui.bounds("hub-switcher");
    ui.press("secondary-,");
    ui.click("settings-all");
    assert_eq!(ui.bounds("hub-switcher"), switcher, "Settings keeps the width that fit beside the changes");
    ui.click("settings-back");

    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));

    assert_eq!(left_shown(&mut ui), LEFT_USUALLY, "on Home, where no changes show");

    show(&mut ui, &workspace);
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.0), px(300.0)), "back in the workspace");
    ui.allow_motion();

    ui.click("toggle-sidebar");

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.0), px(300.0)), "nothing has moved yet");
    // A slide slows as it arrives, so a tenth of its time takes it about a quarter of the way.
    slide_on(&mut ui, 0.1);
    let (left, right) = (left_shown(&mut ui), right_shown(&mut ui));
    assert!(left < px(240.0) && px(300.0) < right && right < RIGHT_USUALLY, "partway: {left:?} and {right:?}");
    assert!(px(900.0) - left - right >= px(359.0), "with the room between them all the way");
    slide_on(&mut ui, 1.0);
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY, "and the one on the right has its usual width once it's gone");
}

#[gpui_kit::test]
fn under_an_error_the_header_starts_at_the_windows_edge_and_the_button_leaves_the_error_alone(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.click("toggle-sidebar");
    let button = ui.bounds("toggle-sidebar");
    assert_eq!(ui.bounds("workspace-title").left(), button.right() + px(16.0));

    show_an_error(&mut ui);

    let title = ui.bounds("workspace-title");
    assert!(title.top() >= button.bottom(), "the header is below the button: {title:?}");
    assert_eq!(title.left(), px(16.0));
    let error = ui.bounds("error-text");
    assert!(error.left() >= button.right(), "the error starts after the button: {error:?}");

    ui.click("toggle-sidebar");

    assert!(ui.has(LEFT_EDGE), "the sidebar shows again");
    assert!(ui.view().error.is_some(), "and the error is still there");
}

#[gpui_kit::test]
fn a_narrow_window_folds_changes_first_and_remembers_both_widths(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    let wide = window_width(&mut ui);
    drag_edge(&mut ui, LEFT_EDGE, px(345.0));
    drag_edge(&mut ui, RIGHT_EDGE, wide - px(510.0));
    ui.input("half");

    resize(&mut ui, px(880.0));
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(220.0), px(300.0)));
    for width in [879.0, 580.0] {
        resize(&mut ui, px(width));
        assert!(ui.has(LEFT_EDGE) && !ui.has("sidebar-tab-changes"));
        assert!(ui.bounds("toggle-diff").right() <= px(width));
    }
    for width in [579.0, 480.0] {
        resize(&mut ui, px(width));
        assert!(!ui.has("sidebar-add") && !ui.has("sidebar-tab-changes"));
        assert!(ui.bounds("workspace-title").left() > ui.bounds("toggle-sidebar").right());
    }
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed");
    resize(&mut ui, wide);
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(345.0), px(510.0)));
}

#[gpui_kit::test]
fn either_sidebar_can_open_over_the_chat_without_changing_which_stay_open(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = with_two_workspaces(cx);
    let wide = window_width(&mut ui);
    ui.click("toggle-sidebar");
    resize(&mut ui, px(660.0));
    assert_eq!(right_shown(&mut ui), px(300.0));
    resize(&mut ui, px(659.0));
    assert!(!ui.has(RIGHT_EDGE));
    resize(&mut ui, px(480.0));
    let title = ui.bounds("workspace-title");
    ui.click("toggle-diff");
    assert!(ui.has("sidebar-tab-changes") && !ui.has(RIGHT_EDGE));
    assert_eq!(ui.bounds("workspace-title").left(), title.left());
    ui.click_at(point(px(100.0), px(200.0)));
    assert!(!ui.has("sidebar-tab-changes"));

    ui.press("secondary-shift-b");
    assert!(ui.has("sidebar-tab-changes"));
    ui.press("secondary-b");
    assert!(ui.has("sidebar-add") && !ui.has(LEFT_EDGE) && !ui.has("sidebar-tab-changes"));
    ui.click(SharedString::from(format!("workspace-{other}")));
    ui.wait("the selected workspace", |ui| ui.view().selected() == Some(&other) && !ui.has("sidebar-add"));

    resize(&mut ui, wide);
    assert!(!ui.has(LEFT_EDGE) && ui.has(RIGHT_EDGE));
}

#[gpui_kit::test]
fn a_file_opens_in_the_space_the_temporary_sidebar_covered(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = crate::all_files::browsing_on_a_hub(cx);
    resize(&mut ui, px(580.0));
    ui.click("toggle-diff");
    ui.wait("the files over the workspace", |ui| ui.has("all-file-notes.md"));
    assert!(ui.has(LEFT_EDGE));
    ui.click("all-file-notes.md");
    ui.wait("the file to open", |ui| ui.has("show-file-tab") && !ui.has("sidebar-tab-all-files"));
    assert!(ui.has(LEFT_EDGE));
    resize(&mut ui, px(480.0));
    ui.click("toggle-sidebar");
    assert!(ui.has("sidebar-add"));
    let toggle = ui.bounds("toggle-diff").center();
    ui.click_at(toggle);
    assert!(!ui.has("sidebar-add") && !ui.has("sidebar-tab-all-files"), "the click only dismisses the list");
}
