//! The device and the selected service keep their choices independently.

use desktop::updates;
use gpui_kit::TestAppContext;
use protocol::client::updates::{Channel, Check, Reading, UpdateRefusal, UpdateResult};
use test_hub::{HubBuild, TestHub};

use super::open_settings;
use crate::support::Ui;

const HUB: &str = "settings-page-hub-updates";
const CHANNEL: &str = "release-channel";
const CHECK: &str = "check-for-updates";

#[gpui_kit::test]
fn the_app_and_the_hub_it_starts_share_one_page_and_a_switch_drops_a_ready_update(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::on_demand()).build();
    let before = hub.hub().store().preferences().unwrap().channel;
    let mut ui = Ui::open_on(cx, &hub);
    ui.cx.update(|cx| updates::show_ready("1.2.0", cx));
    ui.click("version");

    assert!(ui.has("restart-to-update"));
    assert!(!ui.has(HUB));
    ui.pick_item(CHANNEL, "Edge, Every change as it ships");
    ui.wait("the app to save Edge", |ui| {
        std::fs::read_to_string(ui.settings_file()).is_ok_and(|s| s.contains(r#""update_channel": "edge""#))
    });
    assert!(!ui.has("restart-to-update"));
    assert_eq!(hub.hub().store().preferences().unwrap().channel, before);
}

#[gpui_kit::test]
fn a_service_checks_without_installing_and_switches_without_changing_the_app(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.set_hub_update(Check::Checked(Reading { at_ms: test_hub::NOW_MS, version: None }), None);
    let mut ui = Ui::open_on(cx, &hub);
    ui.cx.update(updates::show_up_to_date);
    open_settings(&mut ui);
    ui.click(HUB);
    ui.wait("the service channel", |ui| ui.has(CHANNEL) && ui.on(CHECK));
    let check = hub.wire().hold_seven_requests("HubUpdates.check");
    ui.click(CHECK);
    ui.wait("the pending check", |ui| check.held() == 1 && !ui.has(CHECK));
    assert!(ui.on(CHANNEL));
    ui.pick_item(CHANNEL, "Edge, Every change as it ships");
    ui.wait("the service to save Edge", |_| hub.hub().store().preferences().unwrap().channel == Channel::Edge);
    check.let_go();
    ui.click("settings-app");
    ui.click("settings-page-updates");
    assert!(!ui.labelled("Release channel: Stable").is_empty());
    assert_eq!(hub.asked().count("HubUpdates.update"), 0);
    assert_eq!(hub.asked().count("HubUpdates.check_and_update"), 0);
}

#[gpui_kit::test]
fn a_pending_channel_change_leaves_check_available_and_shows_the_hubs_refusal(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.set_hub_update(Check::Checked(Reading { at_ms: test_hub::NOW_MS, version: None }), None);
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(HUB);
    ui.wait("the service channel", |ui| ui.on(CHANNEL) && ui.on(CHECK));
    let refused = UpdateRefusal::UnknownChannel;
    let save = hub.wire().hold_seven_replies("HubUpdates.set_channel", UpdateResult::Err(refused));

    ui.pick_item(CHANNEL, "Edge, Every change as it ships");
    ui.wait("the pending choice", |ui| save.held() == 1 && ui.off(CHANNEL));
    assert!(ui.on(CHECK));
    save.let_go();

    ui.wait("the reason for refusing the choice", |ui| ui.on(CHANNEL) && ui.has("hub-channel-error"));
    assert_eq!(ui.label(CHANNEL).as_deref(), Some("Release channel: Stable"));
}

#[gpui_kit::test]
fn an_older_service_still_offers_updates_but_no_channel_or_check_command(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.set_hub_channel(None, false);
    hub.offer_hub_update("1.2.0");
    let mut ui = Ui::open_on(cx, &hub);
    ui.cx.update(|cx| updates::show_ready("1.3.0", cx));
    open_settings(&mut ui);
    ui.click(HUB);
    ui.wait("the hub offer even with an app update ready", |ui| ui.on("update-hub"));
    assert!(!ui.has(CHANNEL));
    assert!(!ui.has(CHECK));
    ui.click("update-hub");
    ui.wait("the hub to receive the request", |_| hub.asked().count("HubUpdates.update") == 1);
}

#[gpui_kit::test]
fn a_newer_services_channel_is_neither_guessed_nor_offered_as_a_choice(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.set_hub_channel(Some(Channel::Unknown), false);
    hub.offer_hub_update("1.2.0");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(HUB);
    ui.wait("the update on the unfamiliar channel", |ui| ui.on("update-hub"));
    assert!(!ui.has(CHANNEL));
    assert!(!ui.has(CHECK));
}

#[gpui_kit::test]
fn reconnecting_keeps_the_current_channel_and_never_repeats_a_pending_choice(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(HUB);
    ui.wait("the service channel", |ui| ui.on(CHANNEL));
    let held = hub.wire().hold_seven_replies("HubUpdates.set_channel", UpdateResult::Ok(()));
    ui.pick_item(CHANNEL, "Edge, Every change as it ships");
    ui.wait("the pending choice", |ui| held.held() == 1 && ui.off(CHANNEL));

    let next = hub.connector_with_seven()(&"desktop".into()).unwrap();
    ui.view().hub().carry_on_to(&next);
    ui.redraw();
    hub.set_hub_channel(Some(Channel::Edge), false);
    ui.wait("the new connection's channel", |ui| {
        ui.off(CHANNEL) && ui.label(CHANNEL).as_deref() == Some("Release channel: Edge")
    });
    hub.set_hub_channel(Some(Channel::Stable), false);
    ui.wait("a later choice from another device", |ui| ui.label(CHANNEL).as_deref() == Some("Release channel: Stable"));

    held.let_go();
    ui.wait("the original command to finish", |ui| ui.on(CHANNEL));
    assert_eq!(ui.label(CHANNEL).as_deref(), Some("Release channel: Stable"));
    assert_eq!(hub.asked().count("HubUpdates.set_channel"), 1);
}
