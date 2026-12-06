#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Pixels, SharedString, TestAppContext, point, px, size};
use protocol::model::{SessionStatus, WorkspaceId};

use crate::support::{FakeHub, Ui};

const LEFT_EDGE: &str = "left-sidebar-edge";
const RIGHT_EDGE: &str = "right-sidebar-edge";
/// How wide each sidebar is until it's dragged, which `docs/spec/sidebar/hiding-and-widening.md` calls its usual width.
const LEFT_USUALLY: Pixels = px(290.);
const RIGHT_USUALLY: Pixels = px(432.);

fn with_two_workspaces(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspaces = ["ledger", "points"].map(|name| world.workspace(&repo, name));
    for workspace in &workspaces {
        world.chat(workspace, SessionStatus::Idle, Vec::new());
    }
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the sidebar of changes", |ui| ui.has(RIGHT_EDGE));
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    (fake, ui, other)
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
    ui.cx.update_window(ui.handle, |_, window, cx| window.drag(from, point(to, down), cx)).unwrap();
    ui.frame();
}

/// Too narrow for both sidebars at their usual widths, so the right gives way to 300px and the left to 240px.
fn narrow_the_window(ui: &mut Ui) {
    ui.cx.simulate_window_resize(ui.handle, size(px(900.), px(800.)));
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
#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "the-button-at-the-window-s-top-left-hides-the-sidebar-and-shows-it-again"
)]
#[spec_link::spec("sidebar/hiding-and-widening.md", "while-the-sidebar-is-hidden-the-main-pane-widens-into-its-room")]
#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "both-sidebars-slide-open-and-shut-each-moving-out-past-its-edge-of-the-window"
)]
#[gpui_kit::test]
fn the_button_beside_the_windows_buttons_hides_the_sidebar_and_shows_it_again(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    assert!(ui.has("add-project") && ui.has(LEFT_EDGE));
    let button = ui.bounds("toggle-sidebar");
    let title = ui.bounds("workspace-title");
    ui.input("half");

    ui.click("toggle-sidebar");

    assert!(!ui.has("add-project") && !ui.has(LEFT_EDGE), "none of the sidebar is drawn");
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed", "the composer still has the keys");
    assert_eq!(ui.bounds("toggle-sidebar"), button, "the button stays where it was");
    let moved = ui.bounds("workspace-title");
    assert!(moved.left() > button.right(), "the header starts after the button: {moved:?}");
    assert!(moved.left() < title.left(), "and the workspace has the sidebar's room: {moved:?}");
    assert_eq!(crate::menus::items(&ui, "View")[0], "Show Sidebar");

    ui.press("secondary-b");

    assert!(ui.has("add-project"), "Cmd-B shows it again");
    assert_eq!(crate::menus::items(&ui, "View")[0], "Hide Sidebar");
    assert_eq!(ui.bounds("workspace-title"), title);
    ui.click("toggle-diff");
    assert!(!ui.has(RIGHT_EDGE), "the sidebar of changes goes at once too");

    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let search = ui.bounds("home-search");
    assert_eq!(search.left(), LEFT_USUALLY + px(16.), "beside the sidebar, Home starts where a header does");

    ui.click("toggle-sidebar");

    let search = ui.bounds("home-search");
    assert_eq!(search.left(), button.right() + px(16.), "Home's search starts after the button: {search:?}");
    assert!(ui.has("home-page") && !ui.has("add-project"));
}

/// Each edge is dragged in the strip along the top too, where a press that nothing takes moves the window, which the
/// test window panics at.
#[spec_link::spec("sidebar/hiding-and-widening.md", "dragging-a-sidebar-s-inner-edge-makes-it-wider-or-narrower")]
#[gpui_kit::test]
fn a_sidebar_is_as_wide_as_its_edge_was_dragged_to_in_every_workspace_and_in_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = with_two_workspaces(cx);
    assert_eq!(left_shown(&mut ui), LEFT_USUALLY);
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY);

    drag_edge(&mut ui, LEFT_EDGE, px(350.));
    let to = window_width(&mut ui) - px(500.);
    drag_edge(&mut ui, RIGHT_EDGE, to);

    assert_eq!(left_shown(&mut ui), px(350.));
    assert_eq!(right_shown(&mut ui), px(500.));
    assert_eq!(ui.bounds("workspace-title").left(), px(350. + 16.), "the workspace starts where it ends");

    let in_the_strip = px(20.);
    drag_edge_at(&mut ui, LEFT_EDGE, in_the_strip, px(360.));
    let to = window_width(&mut ui) - px(510.);
    drag_edge_at(&mut ui, RIGHT_EDGE, in_the_strip, to);

    let dragged = (px(360.), px(510.));
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), dragged, "dragged in the strip along the top");

    ui.click("toggle-sidebar");
    ui.click("toggle-sidebar");
    show(&mut ui, &other);

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), dragged, "hidden, shown again and in another workspace");

    ui.press("secondary-,");

    assert_eq!(ui.bounds("settings-back").right(), px(360. - 12.), "Settings has Back at its top right");
}

#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "both-sidebars-slide-open-and-shut-each-moving-out-past-its-edge-of-the-window"
)]
#[gpui_kit::test]
fn a_sidebar_slides_shut_and_whats_beside_it_moves_with_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.allow_motion();
    let button = ui.bounds("toggle-sidebar");

    ui.click("toggle-sidebar");
    ui.click("toggle-diff");

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (LEFT_USUALLY, RIGHT_USUALLY), "each starts where it was");
    assert_eq!(ui.bounds("workspace-title").left(), LEFT_USUALLY + px(16.));
    slide_on(&mut ui, 0.5);

    let (left, right) = (left_shown(&mut ui), right_shown(&mut ui));
    assert!(px(0.) < left && left < LEFT_USUALLY, "partway shut: {left:?}");
    assert!(px(0.) < right && right < RIGHT_USUALLY, "partway shut: {right:?}");
    let tab = ui.bounds("sidebar-tab-changes");
    assert!(tab.right() > window_width(&mut ui), "the rest of it is past the window's edge: {tab:?}");
    let title = ui.bounds("workspace-title").left();
    assert_eq!(title, left.max(button.right()) + px(16.), "the header starts where the sidebar ends, or the button");
    let across = window_width(&mut ui);
    assert_eq!(ui.bounds("toggle-diff").right(), across - right - px(12.), "and ends where the other starts");

    slide_on(&mut ui, 0.6);
    assert!(!ui.has(LEFT_EDGE) && !ui.has(RIGHT_EDGE), "shut, they're not drawn");
    assert_eq!(ui.bounds("workspace-title").left(), button.right() + px(16.));
    // The composer moved with the sidebar, so the frame it arrived on reports where its caret went on the next.
    ui.bring_the_next_frame();
    assert_eq!(slide_on(&mut ui, 0.1), 0, "and nothing asks for another frame");
}

#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "both-sidebars-slide-open-and-shut-each-moving-out-past-its-edge-of-the-window"
)]
#[gpui_kit::test]
fn a_sidebar_turned_back_partway_slides_from_where_it_had_got_to(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.click("toggle-sidebar");
    ui.allow_motion();

    ui.click("toggle-sidebar");

    assert!(!ui.has(LEFT_EDGE), "none of it shows yet");
    slide_on(&mut ui, 0.5);
    let partway = left_shown(&mut ui);
    assert!(px(0.) < partway && partway < LEFT_USUALLY, "partway open: {partway:?}");

    ui.click("toggle-sidebar");
    assert_eq!(left_shown(&mut ui), partway);
    ui.settle(look::motion::PANEL);
    assert!(!ui.has(LEFT_EDGE));
}

#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "both-sidebars-slide-open-and-shut-each-moving-out-past-its-edge-of-the-window"
)]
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
    assert!(left > px(102.), "the sidebar still covers the button: {left:?}");
    assert_eq!(title, left + px(16.));
}

#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "in-a-window-too-narrow-for-both-sidebars-at-their-widths-the-sidebar-of-changes-gives-way-first-and-then-the-sidebar-on-the-left"
)]
#[gpui_kit::test]
fn in_a_narrow_window_a_sidebar_leaves_its_room_where_its_not_drawn_and_as_it_slides_away(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    let workspace = ui.view().selected().cloned().unwrap();
    narrow_the_window(&mut ui);
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.), px(300.)));

    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));

    assert_eq!(left_shown(&mut ui), LEFT_USUALLY, "on Home, where no changes show");

    show(&mut ui, &workspace);
    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.), px(300.)), "back in the workspace");
    ui.allow_motion();

    ui.click("toggle-sidebar");

    assert_eq!((left_shown(&mut ui), right_shown(&mut ui)), (px(240.), px(300.)), "nothing has moved yet");
    // A slide slows as it arrives, so a tenth of its time takes it about a quarter of the way.
    slide_on(&mut ui, 0.1);
    let (left, right) = (left_shown(&mut ui), right_shown(&mut ui));
    assert!(left < px(240.) && px(300.) < right && right < RIGHT_USUALLY, "partway: {left:?} and {right:?}");
    assert!(px(900.) - left - right >= px(359.), "with the room between them all the way");
    slide_on(&mut ui, 1.);
    assert_eq!(right_shown(&mut ui), RIGHT_USUALLY, "and the one on the right has its usual width once it's gone");
}

#[spec_link::spec("sidebar/hiding-and-widening.md", "while-the-sidebar-is-hidden-the-main-pane-widens-into-its-room")]
#[gpui_kit::test]
fn under_an_error_the_header_starts_at_the_windows_edge_and_the_button_leaves_the_error_alone(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = with_two_workspaces(cx);
    ui.click("toggle-sidebar");
    let button = ui.bounds("toggle-sidebar");
    assert_eq!(ui.bounds("workspace-title").left(), button.right() + px(16.));

    show_an_error(&mut ui);

    let title = ui.bounds("workspace-title");
    assert!(title.top() >= button.bottom(), "the header is below the button: {title:?}");
    assert_eq!(title.left(), px(16.));
    let error = ui.bounds("error-text");
    assert!(error.left() >= button.right(), "the error starts after the button: {error:?}");

    ui.click("toggle-sidebar");

    assert!(ui.has(LEFT_EDGE), "the sidebar shows again");
    assert!(ui.view().error.is_some(), "and the error is still there");
}

#[spec_link::spec("sidebar/hiding-and-widening.md", "while-the-sidebar-is-hidden-the-main-pane-widens-into-its-room")]
#[gpui_kit::test]
fn a_hidden_sidebar_stays_hidden_in_another_workspace(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = with_two_workspaces(cx);

    ui.click("toggle-sidebar");
    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, |view, cx| view.select(other.clone(), cx)));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());

    assert!(!ui.has(LEFT_EDGE) && !ui.has("add-project"), "still hidden");
}
