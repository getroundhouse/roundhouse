//! What a search leaves is `settings::page`'s rule, which its unit tests pin.

#![cfg(test)]

use gpui_kit::{
    AppContext as _, InputEvent as _, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext, point,
    px, size,
};

use super::made_up::in_a_workspace;
use super::{KEEP_AWAKE, open_settings, settings_showing};
use crate::support::Ui;

const THINKING: &str = "Always expand thinking";

fn left(ui: &mut Ui<'_>) -> (bool, bool) {
    (!ui.labelled(THINKING).is_empty(), !ui.labelled(KEEP_AWAKE).is_empty())
}

fn search_for(ui: &mut Ui<'_>, typed: &str) {
    ui.press("secondary-f");
    ui.input(typed);
    ui.frame();
}

fn type_after(ui: &mut Ui<'_>, typed: &str) {
    ui.input(typed);
    ui.frame();
}

#[gpui_kit::test]
fn the_search_leaves_what_matches_what_is_typed_there_and_the_keys_still_reach_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    open_settings(&mut ui);
    assert_eq!(left(&mut ui), (true, false), "App settings opens on the device’s General page");
    let app = ui.labelled("App settings");
    assert_eq!(app[0].selected(), Some(true), "App settings stays selected beside its open page");
    let general = ui.labelled("General");
    assert_eq!(general.len(), 2, "the app and the hub each have a General page");
    assert_eq!(general.iter().filter(|row| row.selected() == Some(true)).count(), 1);

    ui.press("tab");
    type_after(&mut ui, "awake");
    assert_eq!(left(&mut ui), (false, true), "Tab: what's typed after it finds a setting by what it's called");

    click_at(&mut ui, point(px(700.0), px(300.0)));
    type_after(&mut ui, " nothing like it");
    assert_eq!(left(&mut ui), (false, true), "a press on the page: what's typed after it isn't in the search");
    ui.press("escape");
    assert!(!settings_showing(&mut ui), "a press on the page: Escape still goes back");

    open_settings(&mut ui);
    assert_eq!(left(&mut ui), (true, false), "after Escape: Settings opens again with nothing in the search");
    search_for(&mut ui, "awake");
    assert_eq!(left(&mut ui), (false, true), "Cmd-F puts the cursor in the search");
    search_for(&mut ui, "thinking");
    assert_eq!(left(&mut ui), (true, false), "Cmd-F again: what's typed takes the place of what was");

    // The strip along the top stands in for a title bar in Settings too, so pressing it leaves the cursor where it
    // was.
    click_at(&mut ui, point(px(700.0), px(20.0)));
    type_after(&mut ui, " nothing like it");
    assert_eq!(left(&mut ui), (false, false), "a press on the strip: what's typed after it goes on in the search");
    assert!(ui.has("settings-nothing-found"), "a search that matches nothing says so");
    assert!(ui.labelled("General").is_empty(), "a search that matches nothing leaves no page's row either");
    assert!(!ui.has("settings-app"));

    // Cmd-F selects what's typed on every platform, where the kit's own key for that is only Cmd-A on a Mac.
    ui.press("secondary-f");
    ui.press("backspace");
    assert!(!ui.has("settings-nothing-found"), "with the search emptied, nothing-found goes");
    assert_eq!(left(&mut ui), (true, false), "with the search emptied, the page shows again");

    ui.click("settings-page-hub-general");
    assert_eq!(left(&mut ui), (false, true));
    assert_eq!(ui.labelled("App settings")[0].selected(), Some(false), "a hub page leaves App settings unselected");
    ui.click("settings-app");
    assert_eq!(left(&mut ui), (true, false), "App settings reopens the device’s General page");

    search_for(&mut ui, "awake");
    ui.click("settings-back");
    assert!(!settings_showing(&mut ui), "the button goes back from the search");
    open_settings(&mut ui);
    assert_eq!(left(&mut ui), (true, false), "after the button: Settings opens again with nothing in the search");

    for key in ["escape", "secondary-w"] {
        search_for(&mut ui, "awake");
        assert_eq!(left(&mut ui), (false, true), "{key}: the cursor is in the search, with something typed");
        ui.press(key);
        assert!(!settings_showing(&mut ui), "{key} goes back from the search too");
        open_settings(&mut ui);
    }
}

/// Presses and lets go of the left button at `position`, without moving, so it's no drag.
fn click_at(ui: &mut Ui<'_>, position: Point<Pixels>) {
    let down = MouseDownEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() };
    let up = MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() };
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        })
        .unwrap();
    ui.frame();
}

#[gpui_kit::test]
fn in_a_page_wide_window_the_search_reports_an_empty_result_and_opens_a_hub_page(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    ui.cx.simulate_window_resize(ui.handle, size(px(480.0), px(760.0)));
    open_settings(&mut ui);
    assert_eq!(left(&mut ui), (true, false));
    search_for(&mut ui, "nothing like it");
    assert!(ui.has("settings-nothing-found"));
    search_for(&mut ui, "awake");
    ui.click("settings-page-hub-general");
    assert_eq!(left(&mut ui), (false, true));
    ui.click("settings-back");
    assert!(ui.has("settings-page-hub-general"));
    ui.click("settings-back");
    assert!(!settings_showing(&mut ui));
}

#[gpui_kit::test]
fn narrowing_the_window_while_typing_keeps_the_search(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    open_settings(&mut ui);
    search_for(&mut ui, "thin");
    for (width, typed) in [(800.0, "ki"), (480.0, "ng")] {
        ui.cx.simulate_window_resize(ui.handle, size(px(width), px(760.0)));
        ui.frame();
        type_after(&mut ui, typed);
        assert!(ui.has("settings-app") && !ui.has("settings-page-hub-general"));
    }
    ui.click("settings-app");
    ui.click("settings-page-general");
    assert_eq!(left(&mut ui), (true, false));
}
