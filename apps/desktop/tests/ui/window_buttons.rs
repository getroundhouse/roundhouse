//! GPUI's Windows backend works each button from a press the app lets propagate, so these check what the app does
//! with the press.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::app::{TitleBar, the_title_bar_is};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, DispatchEventResult, ElementId, InputEvent as _, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, TestAppContext, px, size,
};
use protocol::model::{Local, OwnPullRequest, SessionStatus};

use crate::support::{FakeHub, Ui, open_on_the_world};

const BUTTONS: Pixels = px(138.);

const BUTTON_IDS: [&str; 3] = ["window-minimize", "window-maximize", "window-close"];

fn in_a_workspace(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let pull_request = protocol::fixtures::checked(protocol::fixtures::pull_request(7), 0, 1, 0);
    let check_failed = OwnPullRequest { pull_request, local: Local::default() };
    world.github_says.pull_requests.insert(workspace, check_failed);
    let (fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    (fake, ui)
}

#[spec_link::spec("window/windows-buttons.md", "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip")]
#[gpui_kit::test]
fn on_windows_the_window_has_windows_three_buttons_at_the_right_end_of_the_strip(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_fake, mut ui) = in_a_workspace(cx);
    let across = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size().width).unwrap();

    let drawn = BUTTON_IDS.map(|id| ui.bounds(id));

    let labels = ["Minimize", "Maximize", "Close"].map(|label| ui.labelled(label).len());
    assert_eq!(labels, [1, 1, 1], "each is labelled for a screen reader");
    for (id, bounds) in BUTTON_IDS.iter().zip(&drawn) {
        assert_eq!(
            bounds.size,
            size(px(46.), look::BarSize::Regular.height()),
            "{id} is 46px wide, as tall as the strip"
        );
        assert_eq!(bounds.top(), px(0.), "{id} is in the strip");
    }
    let lefts = drawn.map(|bounds| bounds.left());
    assert_eq!(
        lefts,
        [across - BUTTONS, across - px(92.), across - px(46.)],
        "side by side, in that order, to the end"
    );
}

#[spec_link::spec(
    "window.md",
    "the-window-s-buttons-which-close-it-and-change-its-size-are-where-the-platform-puts-a-window-s-buttons"
)]
#[gpui_kit::test]
fn off_windows_the_app_draws_no_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::App, cx));
    let (_fake, mut ui) = in_a_workspace(cx);

    let drawn: Vec<&str> = BUTTON_IDS.into_iter().filter(|id| ui.has(*id)).collect();

    assert!(drawn.is_empty(), "the system has a Mac's, and Linux has none in the strip: {drawn:?}");
}

#[spec_link::spec("window/windows-buttons.md", "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip")]
#[gpui_kit::test]
fn on_windows_a_press_on_a_window_button_goes_on_to_windows_and_nothing_in_the_app_hears_it(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_fake, mut ui) = in_a_workspace(cx);

    for id in BUTTON_IDS {
        let pressed = click(&mut ui, id);

        assert!(pressed.propagate, "Windows hears the press on {id}");
        assert!(!pressed.default_prevented, "nothing under {id} took it, the strip included");
    }
}

/// A dialog's backdrop fills the window over the app, and is a title bar to Windows, so the buttons are drawn over it.
#[spec_link::spec("window/windows-buttons.md", "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip")]
#[gpui_kit::test]
fn on_windows_the_window_buttons_are_over_an_open_dialog(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_fake, mut ui) = in_a_workspace(cx);
    ui.open_new_workspace();

    for id in BUTTON_IDS {
        let pressed = click(&mut ui, id);

        assert!(pressed.propagate && !pressed.default_prevented, "nothing in the dialog heard the press on {id}");
    }
    assert!(ui.has_dialog(), "and the dialog stays open");
}

#[spec_link::spec("window/windows-buttons.md", "nothing-in-the-strip-runs-under-the-window-s-buttons")]
#[gpui_kit::test]
fn on_windows_the_pull_requests_bar_at_its_narrowest_ends_before_the_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_fake, mut ui) = in_a_workspace(cx);
    ui.cx.simulate_window_resize(ui.handle, size(px(900.), px(800.)));
    ui.wait("the bar to offer Fix checks", |ui| ui.shows_label("pull-request-bar", "Fix checks"));

    let across = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size().width).unwrap();
    let ends = ui.cx.update_window(ui.handle, |_, window, _| window.find("pull-request-action").bounds().right());

    let ends = ends.unwrap();
    assert!(ends <= across - BUTTONS, "the action ends at {ends:?}, past where the buttons start");
    assert!(!ui.visible("pull-request"), "the number went to make room");
}

/// The pull request's bar is in `on_windows_the_pull_requests_bar_at_its_narrowest_ends_before_the_window_buttons`.
#[spec_link::spec(
    "window.md",
    "the-app-draws-no-title-bar-so-the-sidebar-and-the-workspace-s-header-run-up-to-the-window-s-top-edge"
)]
#[spec_link::spec("window/windows-buttons.md", "nothing-in-the-strip-runs-under-the-window-s-buttons")]
#[gpui_kit::test]
fn on_windows_the_header_an_error_and_homes_bar_stop_short_of_the_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_fake, mut ui) = in_a_workspace(cx);
    let across = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size().width).unwrap();
    let buttons_start = across - BUTTONS;
    ui.click("toggle-diff");
    ui.wait("the sidebar of changes to close", |ui| !ui.changes_open());

    let header_ends = ui.bounds("toggle-diff").right();
    crate::sidebars::show_an_error(&mut ui);
    let error = ui.bounds("error-text");
    let error_ends = ui.bounds("dismiss-error").right();
    let header = ui.bounds(look::Region::Header.id());
    ui.click("dismiss-error");
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    let homes_bar_ends = ui.bounds("home-create").right();

    assert!(header_ends <= buttons_start, "the header's last button ends at {header_ends:?}");
    assert!(error_ends <= buttons_start, "the error's last button ends at {error_ends:?}");
    assert!(error.top() < look::BarSize::Regular.height(), "the error is in the strip: {error:?}");
    assert!(header.top() >= error.bottom(), "the header is below the error: {header:?}");
    assert!(homes_bar_ends <= buttons_start, "Home's bar's last button ends at {homes_bar_ends:?}");
}

/// Presses the left button on `id` and lets it go, and says what the window did with the press, which is what GPUI's
/// Windows backend goes by: a press that propagates goes on to Windows.
fn click(ui: &mut Ui<'_>, id: &'static str) -> DispatchEventResult {
    ui.frame();
    let at: Point<Pixels> =
        ui.cx.update_window(ui.handle, |_, window, _| window.find(ElementId::from(id)).bounds().center()).unwrap();
    let down = MouseDownEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() };
    let up = MouseUpEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() };
    let pressed =
        ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(down.to_platform_input(), cx)).unwrap();
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(up.to_platform_input(), cx)).unwrap();
    ui.frame();
    pressed
}
