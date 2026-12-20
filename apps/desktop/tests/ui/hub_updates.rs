//! Keep a hub update visible through a disconnect only once the hub confirms it.

use gpui_kit::TestAppContext;
use protocol::client::{ClientRequest, ClientResponse};
use protocol::model::{HubUpdate, Rev, SessionStatus, UpdateAttempt};
use test_hub::TestHub;

use crate::catching_up::connect_again;
use crate::support::{one_chat, open_on_the_chat};

fn offer(hub: &TestHub) {
    hub.observe(protocol::fixtures::observed::release_offered(Some("1.2.3")));
    hub.set_hub_update(HubUpdate { looked_at_ms: 1, problem: None, attempt: None, rev: Rev::default() });
}

#[gpui_kit::test]
fn a_hub_update_from_another_device_stays_in_the_sidebar_until_caught_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let held = hub.wire().held_list.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let update =
        |attempt| hub.set_hub_update(HubUpdate { looked_at_ms: 1, problem: None, attempt, rev: Rev::default() });
    update(Some(UpdateAttempt::UnderWay { to: "1.2.3".into() }));
    ui.wait("the hub to report its update", |ui| ui.has("update-card") && ui.has("update-details"));
    held.hold();
    connect_again(&mut ui);
    ui.wait("the new connection's list", |_| held.held() > 0);

    assert!(ui.has("update-card"));
    assert!(!ui.has("update-details"));
    assert!(!ui.has("update-hub"));
    assert!(!ui.has("reconnect-strip"));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Updating"));
    ui.click("toggle-sidebar");
    assert!(ui.has("reconnect-strip"));
    assert!(!ui.has("update-card"));
    ui.click("toggle-sidebar");
    assert!(!ui.has("reconnect-strip"));
    assert!(ui.has("update-card"));
    update(None);
    held.let_go();
    ui.wait("the hub to return", |ui| ui.view().is_connected() && !ui.has("update-card"));
    assert!(!ui.label("hub-switcher").unwrap().ends_with(", Updating"));
}

#[gpui_kit::test]
fn losing_the_reply_to_an_update_request_only_says_reconnecting(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    offer(&hub);
    ui.wait("the offer", |ui| ui.has("update-hub"));
    let asked = hub.wire().hold(|request| matches!(request, ClientRequest::HubUpdateTo(_)));
    ui.click("update-hub");
    ui.wait("the update request", |_| asked.held() > 0);
    let held = hub.wire().held_list.clone();
    held.hold();
    connect_again(&mut ui);
    ui.wait("the next list", |_| held.held() > 0);
    assert!(!ui.has("update-card"));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    held.let_go();
    asked.let_go();
    ui.wait("the offer to return", |ui| ui.on("update-hub"));
    assert_eq!(hub.asked().count("hub_update_to"), 1);
}

#[gpui_kit::test]
fn an_accepted_update_keeps_its_card_without_waiting_for_an_update_record(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    offer(&hub);
    hub.wire().respond(|request| matches!(request, ClientRequest::HubUpdateTo(_)), |_| Ok(ClientResponse::Ok));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the offer", |ui| ui.on("update-hub"));
    ui.click("update-hub");
    ui.wait_for_commands();
    let held = hub.wire().held_list.clone();
    held.hold();
    connect_again(&mut ui);
    ui.wait("the next list", |_| held.held() > 0);

    assert!(ui.has("update-card"));
    assert!(!ui.has("update-hub"));
    assert!(!ui.has("update-details"));
    held.let_go();
    ui.wait("the next hub's offer", |ui| ui.on("update-hub"));
    assert_eq!(hub.asked().count("hub_update_to"), 1);
}
