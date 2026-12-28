#![cfg(test)]

use std::time::Duration;

use gpui_kit::{ScrollDelta, TestAppContext, point, px};
use protocol::model::AccountId;
use test_hub::TestHub;

use super::agents::{id, record, says, to_agents};
use super::made_up::{DAY_MS, added, holding_logins, in_agents_of};
use super::settings_showing;
use crate::support::Ui;

const MINUTE_MS: i64 = 60_000;

#[gpui_kit::test]
fn a_login_starts_to_warn_a_month_before_it_ends_with_nothing_else_drawing_the_page_again(cx: &mut TestAppContext) {
    let work = added("claude-login-0001", "Work", 200 * DAY_MS);
    let account = work.id.clone();
    let hub = holding_logins(vec![work]);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the account", |ui| record(ui, &account).is_some());
    let warns_at_ms = record(&ui, &account).unwrap().held_login.unwrap().ends_at_ms.unwrap() - 30 * DAY_MS;
    ui.cx.update(|cx| look::hold_still(warns_at_ms - MINUTE_MS, cx));
    to_agents(&mut ui);
    assert!(says(&mut ui, &account).contains("Connected"));

    ui.cx.update(|cx| look::hold_still(warns_at_ms + MINUTE_MS, cx));
    ui.cx.executor().advance_clock(Duration::from_mins(2));
    ui.frame();

    assert!(says(&mut ui, &account).contains("Ends in"), "{}", says(&mut ui, &account));
}

/// A hub with more accounts than fit, and their IDs in the order Added lists them, which is by name.
fn more_than_fit() -> (TestHub, Vec<AccountId>) {
    let accounts: Vec<_> =
        (1..=16).map(|at| added(&format!("claude-login-{at:04}"), &format!("Account {at:02}"), 200 * DAY_MS)).collect();
    let ids = accounts.iter().map(|account| account.id.clone()).collect();
    (holding_logins(accounts), ids)
}

#[gpui_kit::test]
fn renewing_a_login_brings_the_editor_beside_the_list_into_view(cx: &mut TestAppContext) {
    let (hub, accounts) = more_than_fit();
    let (_hub, mut ui) = in_agents_of(cx, hub);
    let last = accounts.last().unwrap();
    ui.scroll("connection-list", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(ui.visible("preferences"));
    ui.frame();
    assert!(
        ui.visible(id("account", last)),
        "list {:?}, first {:?}, last {:?}",
        ui.bounds("connection-list"),
        ui.bounds(id("account", &accounts[0])),
        ui.bounds(id("account", last))
    );
    ui.click(id("account", last));
    ui.click("renew");
    assert!(ui.visible("submit"));
    let (row, panel) = (ui.bounds(id("account", last)), ui.bounds("accounts-token"));
    assert!(row.right() < panel.left());
}

#[gpui_kit::test]
fn escape_dismisses_the_active_form_before_closing_settings(cx: &mut TestAppContext) {
    let work = added("claude-login-0001", "Work", 200 * DAY_MS);
    let (_hub, mut ui) = in_agents_of(cx, holding_logins(vec![work]));
    ui.click("reserve");
    assert!(ui.has("reserve-panel"));
    ui.press("escape");
    assert!(!ui.has("reserve-panel"));
    ui.click("accounts-connect");
    assert!(ui.has("accounts-panel"));
    ui.press("escape");
    assert!(!ui.has("accounts-panel"));
    assert!(settings_showing(&mut ui));
    ui.press("escape");
    assert!(!settings_showing(&mut ui));
}

/// A test's window holds a page still unless it's let move, so this one lets it.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn a_page_pulled_past_its_top_stretches_as_a_macs_does(cx: &mut TestAppContext) {
    use gpui_kit::{AppContext as _, InputEvent as _, ScrollEvent, TouchPhase};

    let (hub, accounts) = more_than_fit();
    let first = &accounts[0];
    let (_hub, mut ui) = in_agents_of(cx, hub);
    // At this width the page itself scrolls. In the split view the login list scrolls independently.
    ui.cx.simulate_window_resize(ui.handle, gpui_kit::size(px(1010.0), px(660.0)));
    ui.frame();
    assert!(!ui.visible(id("account", accounts.last().unwrap())));
    let rests_at = ui.bounds(id("account", first)).top();
    ui.allow_motion();

    let on = ui.bounds("settings-body").center();
    for (phase, by) in [(TouchPhase::Started, 0.0), (TouchPhase::Moved, 100.0), (TouchPhase::Moved, 100.0)] {
        let pulled = ScrollEvent {
            position: on,
            delta: ScrollDelta::Pixels(point(px(0.0), px(by))),
            touch_phase: phase,
            ..Default::default()
        };
        ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(pulled.to_platform_input(), cx)).unwrap();
        ui.frame();
    }
    ui.bring_the_next_frame();
    ui.frame();

    let pulled_to = ui.bounds(id("account", first)).top();
    assert!(pulled_to > rests_at, "it stretches down from {rests_at:?}, to {pulled_to:?}");
}

#[gpui_kit::test]
fn models_has_a_settings_page_that_saves_the_starting_level_before_the_first_workspace(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_agents_of(cx, TestHub::new());
    ui.click("settings-page-models");
    ui.wait("the starting level", |ui| ui.has("model-start"));
    let first = ui.label(("edit-level", 3usize)).unwrap();
    ui.click("model-start");
    assert_eq!(ui.label(("start-at-level", 3usize)), Some(first));
    ui.click(("start-at-level", 1usize));
    ui.wait("the saved starting level", |ui| ui.label("model-start").as_deref() == Some("New workspaces, Level 2"));
    ui.click("settings-page-agents");
    ui.wait("Agents", |ui| ui.has("accounts-connect"));

    ui.cx.simulate_window_resize(ui.handle, gpui_kit::size(px(480.0), px(820.0)));
    ui.click("settings-back");
    ui.click("settings-page-models");
    ui.wait("the saved level in the narrow layout", |ui| {
        ui.label("model-start").as_deref() == Some("New workspaces, Level 2")
    });
    ui.press("escape");
    ui.wait("Settings to close", |ui| !ui.has("model-start") && !ui.has("settings-back"));
    assert!(ui.view().records().workspaces().is_empty());
}
