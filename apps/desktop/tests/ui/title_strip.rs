//! The platform moves the window, so that it moves is checked by hand, and these check what the app asks of it. The
//! test window panics if anything asks it to move, and does nothing when asked what a double click does.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::app::{TitleBar, the_title_bar_is};
use desktop::lost_release::{self, Button};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, DispatchEventResult, ElementId, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, TestAppContext, point, px,
};

use crate::support::{FakeHub, Ui, with_a_chat};

/// A point on the strip in the header, between the workspace's name and its buttons, where a title bar would be.
const ON_THE_STRIP: Point<Pixels> = point(px(700.), px(20.));

#[spec_link::spec(
    "window.md",
    "the-app-draws-no-title-bar-so-the-sidebar-and-the-workspace-s-header-run-up-to-the-window-s-top-edge"
)]
#[gpui_kit::test]
fn the_sidebar_and_the_workspaces_header_run_up_to_the_windows_top_edge(cx: &mut TestAppContext) {
    let (_fake, mut ui) = in_a_new_workspace(cx);

    let sidebar = ui.bounds(look::Region::LeftSidebar.id());
    let header = ui.bounds(look::Region::Header.id());
    let strip = ui.bounds("top-strip");

    assert_eq!(sidebar.top(), px(0.), "the sidebar starts at the window's top: {sidebar:?}");
    assert_eq!(header.top(), px(0.), "the header starts at the window's top: {header:?}");
    assert_eq!((strip.top(), strip.size.height), (px(0.), header.size.height), "the strip is as tall as the header");
}

/// The test window's move is `unimplemented!()`, so the window being asked to move shows as that panic. On Windows,
/// Windows moves it, as `on_windows_a_press_on_the_empty_strip_goes_on_to_windows_and_leaves_focus_where_it_was` says.
#[spec_link::spec("window.md", "dragging-the-strip-moves-the-window-as-dragging-a-title-bar-does")]
#[gpui_kit::test]
#[should_panic(expected = "not implemented")]
fn dragging_the_strip_moves_the_window(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::App, cx));
    let (_fake, mut ui) = in_a_new_workspace(cx);

    press(&mut ui, ON_THE_STRIP);
    let along = point(ON_THE_STRIP.x + px(40.), ON_THE_STRIP.y);
    ui.send(MouseMoveEvent { position: along, pressed_button: Some(MouseButton::Left), ..Default::default() });
}

/// The test window does nothing for a double click, which the platform answers, so this holds only that the double
/// click doesn't start a move as a press does.
#[spec_link::spec("window.md", "dragging-the-strip-moves-the-window-as-dragging-a-title-bar-does")]
#[gpui_kit::test]
fn a_double_click_on_the_strip_and_a_drag_after_it_start_no_move(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::App, cx));
    let (_fake, mut ui) = in_a_new_workspace(cx);

    press_times(&mut ui, ON_THE_STRIP, 2);
    drag_on(&mut ui, ON_THE_STRIP);

    assert!(ui.has("home"), "the window wasn't asked to move, which the test window panics at");
}

/// A press on the search on Windows is in `on_windows_a_press_on_homes_search_never_reaches_the_strip`.
#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn a_press_on_homes_search_goes_to_the_search_and_starts_no_move(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::App, cx));
    let (_fake, mut ui) = in_a_new_workspace(cx);
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let on = center(&mut ui, "home-search");

    let pressed = press(&mut ui, on);
    drag_on(&mut ui, on);

    assert!(pressed.default_prevented, "the search took the press");
    assert!(ui.has("home-page"), "the window wasn't asked to move, which the test window panics at");
}

#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn a_click_on_the_strip_leaves_the_composer_focused(cx: &mut TestAppContext) {
    let (_fake, mut ui) = in_a_new_workspace(cx);
    ui.input("half");

    press(&mut ui, ON_THE_STRIP);
    ui.send(up(ON_THE_STRIP));

    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed");
}

#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn a_drag_from_a_button_in_the_strip_is_the_buttons(cx: &mut TestAppContext) {
    let (_fake, mut ui) = in_a_new_workspace(cx);

    // Let go off the button, so it isn't a click either.
    let from = center(&mut ui, "toggle-diff");
    let to = point(from.x, from.y + px(200.));
    ui.cx.update_window(ui.handle, |_, window, cx| window.drag(from, to, cx)).unwrap();
    ui.frame();
    assert!(ui.changes_open(), "the sidebar of changes is still open");

    ui.click("toggle-diff");
    assert!(!ui.changes_open());
}

/// GPUI's Windows backend hands Windows a press over the strip that the app lets propagate, and Windows takes it as
/// its title bar's, so one on a button has to stop.
#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn on_windows_a_press_on_a_button_in_the_strip_stays_the_buttons(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    let on = center(&mut ui, "toggle-diff");

    let pressed = press(&mut ui, on);
    ui.send(up(on));

    assert!(!pressed.propagate, "Windows doesn't hear the press");
    assert!(!ui.changes_open(), "the button is clicked");
}

#[cfg(not(target_os = "macos"))]
#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn on_windows_a_press_on_the_button_that_opens_the_menus_opens_them_and_stays_its(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    let on = center(&mut ui, "menus");

    let pressed = press(&mut ui, on);
    ui.send(up(on));

    assert!(!pressed.propagate, "Windows doesn't hear the press");
    assert!(ui.has(crate::support::MENU), "the menus are open");
}

#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn on_windows_a_press_on_a_greyed_out_button_in_the_strip_stops_there(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    assert!(ui.off("regenerate-title"), "a new workspace has no title to make another from");
    let on = center(&mut ui, "regenerate-title");

    let pressed = press(&mut ui, on);

    assert!(!pressed.propagate, "Windows doesn't hear the press");
}

#[spec_link::spec("window.md", "dragging-the-strip-moves-the-window-as-dragging-a-title-bar-does")]
#[spec_link::spec("window.md", "a-press-on-something-in-the-strip-goes-to-that-thing-and-doesn-t-move-the-window")]
#[gpui_kit::test]
fn on_windows_a_press_on_the_empty_strip_goes_on_to_windows_and_leaves_focus_where_it_was(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    ui.input("half");

    let pressed = press(&mut ui, ON_THE_STRIP);
    ui.send(up(ON_THE_STRIP));

    assert!(pressed.propagate, "Windows hears the press, and moves the window");
    assert!(pressed.default_prevented, "the window isn't focused for it");
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed");
}

/// The search hides the strip from the pointer, so Windows takes a press there as an ordinary one in the window, and
/// the strip, which would stop it as it does a press that a control took, never hears it.
#[gpui_kit::test]
fn on_windows_a_press_on_homes_search_never_reaches_the_strip(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let on = center(&mut ui, "home-search");

    let pressed = press(&mut ui, on);

    assert!(pressed.propagate, "nothing stopped it");
    assert!(pressed.default_prevented, "the search took it");
}

/// On Windows GPUI doesn't capture the mouse for a press on the strip, so letting go off the window loses the release.
#[gpui_kit::test]
fn on_windows_a_press_on_a_button_let_go_off_the_window_is_let_go(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_windows(cx);
    let on = center(&mut ui, "toggle-diff");
    assert!(!press(&mut ui, on).propagate, "the press is the button's");
    ui.frame();
    ui.cx.update(|cx| lost_release::the_left_button_is(Button::Up, cx));

    ui.send(MouseMoveEvent { position: point(on.x, px(300.)), pressed_button: None, ..Default::default() });
    ui.send(MouseMoveEvent { position: on, pressed_button: None, ..Default::default() });
    ui.send(up(on));

    assert!(ui.changes_open(), "the button wasn't clicked");
}

fn in_a_new_workspace(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    let repo = world.repo("signals");
    with_a_chat(&mut world, &repo, "ledger");
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the composer", |ui| ui.has(look::Region::Composer.id()));
    (fake, ui)
}

fn on_windows(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    in_a_new_workspace(cx)
}

fn center(ui: &mut Ui<'_>, id: impl Into<ElementId>) -> Point<Pixels> {
    let id = id.into();
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds().center()).unwrap()
}

/// Presses the left button at `position`, and says what the window did with the press, which is what GPUI's Windows
/// backend goes by: a press that propagates goes on to Windows.
fn press(ui: &mut Ui<'_>, position: Point<Pixels>) -> DispatchEventResult {
    press_times(ui, position, 1)
}

/// The press of a click that's the `count`th in a row.
fn press_times(ui: &mut Ui<'_>, position: Point<Pixels>, count: usize) -> DispatchEventResult {
    let down = MouseDownEvent { button: MouseButton::Left, position, click_count: count, ..Default::default() };
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(down.to_platform_input(), cx)).unwrap()
}

/// Moves the pointer along from `from` with the button held, and lets go there.
fn drag_on(ui: &mut Ui<'_>, from: Point<Pixels>) {
    let along = point(from.x + px(40.), from.y);
    ui.send(MouseMoveEvent { position: along, pressed_button: Some(MouseButton::Left), ..Default::default() });
    ui.send(up(along));
}

fn up(position: Point<Pixels>) -> MouseUpEvent {
    MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }
}
