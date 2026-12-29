//! GPUI's Windows backend works each button from a press the app lets propagate, so these check what the app does
//! with the press.

#![cfg(test)]

use desktop::app::{TitleBar, the_title_bar_is};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, DispatchEventResult, ElementId, InputEvent as _, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, TestAppContext, px, size,
};
use protocol::model::{Local, OwnPullRequest, SessionStatus};
use test_hub::TestHub;

use crate::support::Ui;

const BUTTONS: Pixels = px(138.0);

const BUTTON_IDS: [&str; 3] = ["window-minimize", "window-maximize", "window-close"];

fn in_a_workspace(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let pull_request = protocol::fixtures::checked(protocol::fixtures::pull_request(7), 0, 1, 0);
    let check_failed = OwnPullRequest { pull_request, local: Local::default() };
    hub.set_pull_request(&workspace, Some(&check_failed));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    (hub, ui)
}

#[gpui_kit::test]
fn on_windows_a_press_on_a_window_button_goes_on_to_windows_and_nothing_in_the_app_hears_it(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_hub, mut ui) = in_a_workspace(cx);

    for id in BUTTON_IDS {
        let pressed = click(&mut ui, id);

        assert!(pressed.propagate, "Windows hears the press on {id}");
        assert!(!pressed.default_prevented, "nothing under {id} took it, the strip included");
    }
}

/// A dialog's backdrop fills the window over the app, and is a title bar to Windows, so the buttons are drawn over it.
#[gpui_kit::test]
fn on_windows_the_window_buttons_are_over_an_open_dialog(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_hub, mut ui) = in_a_workspace(cx);
    ui.cx.update(|cx| cx.dispatch_action(&desktop::AddRepository));
    ui.wait("Add project", Ui::has_dialog);

    for id in BUTTON_IDS {
        let pressed = click(&mut ui, id);

        assert!(pressed.propagate && !pressed.default_prevented, "nothing in the dialog heard the press on {id}");
    }
    assert!(ui.has_dialog(), "and the dialog stays open");
}

#[gpui_kit::test]
fn on_windows_the_pull_requests_bar_at_its_narrowest_ends_before_the_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_hub, mut ui) = in_a_workspace(cx);
    ui.cx.simulate_window_resize(ui.handle, size(px(900.0), px(800.0)));
    ui.wait("the bar to offer Fix checks", |ui| ui.shows_label("pull-request-bar", "Fix checks"));

    let across = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size().width).unwrap();
    let ends = ui.cx.update_window(ui.handle, |_, window, _| window.find("pull-request-action").bounds().right());

    let ends = ends.unwrap();
    assert!(ends <= across - BUTTONS, "the action ends at {ends:?}, past where the buttons start");
    assert!(!ui.visible("pull-request"), "the number went to make room");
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

#[gpui_kit::test]
fn at_the_minimum_width_windows_buttons_leave_room_for_the_title_and_changes(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_hub, mut ui) = in_a_workspace(cx);
    let width = px(480.0);
    ui.cx.simulate_window_resize(ui.handle, size(width, px(800.0)));
    assert!(ui.bounds("toggle-diff").right() <= width - BUTTONS);
    assert!(ui.bounds("workspace-title").size.width > px(0.0));
    ui.click("toggle-diff");
    ui.wait("the action in the sidebar", |ui| ui.has("pull-request-action"));
    assert!(ui.bounds("pull-request-action").right() <= width - BUTTONS);
}

#[gpui_kit::test]
fn the_way_back_from_each_settings_list_clears_the_window_buttons(cx: &mut TestAppContext) {
    cx.update(|cx| the_title_bar_is(TitleBar::Windows, cx));
    let (_hub, mut ui) = in_a_workspace(cx);
    let width = px(480.0);
    ui.cx.simulate_window_resize(ui.handle, size(width, px(800.0)));
    crate::settings::open_settings(&mut ui);
    for button in ["settings-back", "settings-all", "settings-back"] {
        assert!(ui.bounds(button).right() <= width - BUTTONS);
        ui.click(button);
    }
    assert!(ui.has("workspace-title"));
}
