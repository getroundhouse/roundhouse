//! Keep a hub update visible through a disconnect only once the hub confirms it.

use desktop::app::Updating;
use gpui_kit::TestAppContext;
use protocol::client::updates::{Check, Reading, UpdateAttempt, UpdateOutcome};
use protocol::model::SessionStatus;

use crate::catching_up::connect_again;
use crate::support::{one_chat, open_on_the_chat};

const UPDATE: &str = "HubUpdates.update";

#[gpui_kit::test]
fn a_hub_update_from_another_device_stays_in_the_sidebar_until_caught_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let held = hub.wire().held_list.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let update = |attempt| hub.set_hub_update(Check::Checked(Reading { at_ms: 1, version: None }), attempt);
    update(Some(UpdateAttempt::UnderWay { to: "1.2.3".into() }));
    ui.wait("the hub to report its update", |ui| ui.has("update-card") && ui.has("update-details"));
    held.hold();
    connect_again(&mut ui);
    ui.wait("the new connection's list", |_| held.held() > 0);

    assert!(ui.has("update-card"));
    assert!(!ui.has("update-details"));
    assert!(!ui.has("update-hub"));
    assert!(!ui.has("compact-hub"));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Updating"));
    ui.click("toggle-sidebar");
    assert!(ui.label("compact-hub").unwrap().ends_with(" · Updating"));
    assert!(!ui.has("update-card"));
    ui.click("toggle-sidebar");
    assert!(!ui.has("compact-hub"));
    assert!(ui.has("update-card"));
    update(None);
    held.let_go();
    ui.wait("the hub to return", |ui| ui.view().is_connected() && !ui.has("update-card"));
    assert!(!ui.label("hub-switcher").unwrap().ends_with(", Updating"));
}

#[gpui_kit::test]
fn disconnecting_during_an_update_request_only_says_reconnecting(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    hub.offer_hub_update("1.2.3");
    ui.wait("the offer", |ui| ui.has("update-hub"));
    let requests = ui.view().hub().watch_requests();
    let asked = hub.wire().hold_seven_replies(UPDATE, UpdateOutcome::Updating { to: "1.2.3".into() });
    ui.click("update-hub");
    ui.wait("the update request", |_| asked.held() > 0);
    let held = hub.wire().held_list.clone();
    held.hold();
    connect_again(&mut ui);
    ui.wait("the next list", |_| held.held() > 0);
    assert!(!ui.has("update-card"));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    held.let_go();
    ui.wait("the offer to return", |ui| ui.on("update-hub"));
    ui.wait("the old observer to stop", |_| requests.pending().count == 0);
    assert_eq!(asked.held(), 1);
    asked.let_go();
    ui.wait("the hub to release the late reply", |_| asked.held() == 0);
    ui.frame();
    assert!(ui.on("update-hub"));
    assert_eq!(hub.asked().count(UPDATE), 1);
}

#[gpui_kit::test]
fn an_accepted_update_keeps_its_card_before_the_status_watch_catches_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    hub.offer_hub_update("1.2.3");
    hub.wire().respond_seven(UPDATE, UpdateOutcome::Updating { to: "1.2.4".into() });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the offer", |ui| ui.on("update-hub"));
    ui.click("update-hub");
    ui.wait(
        "the release the hub selected",
        |ui| matches!(ui.build_line().update, Some(Updating::Hub { next, updating: true, .. }) if next == "1.2.4"),
    );
    let held = hub.wire().held_list.clone();
    held.hold();
    connect_again(&mut ui);
    ui.wait("the next list", |_| held.held() > 0);

    assert!(ui.has("update-card"));
    assert!(!ui.has("update-hub"));
    assert!(!ui.has("update-details"));
    held.let_go();
    ui.wait("the next hub's offer", |ui| ui.on("update-hub"));
    assert_eq!(hub.asked().count(UPDATE), 1);
}
