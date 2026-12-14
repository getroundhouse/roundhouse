#![cfg(test)]

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{AppContext as _, InputEvent as _, TestAppContext, TouchEvent, TouchId, TouchPhase, point, px, size};
use test_hub::TestHub;

use crate::support::Phone;

fn measuring(phone: &mut Phone<'_>) -> bool {
    phone.cx.update_window(phone.handle, |_, window, _| window.frame_history().is_some()).unwrap()
}

fn has_control(phone: &mut Phone<'_>, label: &str) -> bool {
    phone.cx.update_window(phone.handle, |_, window, _| !window.find_all_by_label(label).is_empty()).unwrap()
}

#[gpui_kit::test]
fn performance_stats_from_settings_follow_one_moment_across_tabs_and_close(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = crate::support::a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("a connection", |p| p.is_connected());
    phone.cx.simulate_window_resize(phone.handle, size(px(375.0), px(667.0)));
    assert!(!measuring(&mut phone));
    phone.tap("settings");
    phone.tap("show-performance-stats");
    assert!(measuring(&mut phone));
    assert!(phone.has("hub"));
    let card = phone.bounds("performance-stats");
    assert!(card.left() >= px(0.0) && card.right() <= px(375.0) && card.bottom() <= px(667.0));
    assert!(phone.bounds("hide-performance-stats").size.height >= px(44.0));
    phone.tap(("overview-row", 1_usize));
    assert!(phone.has("traffic-chart"));
    phone.tap("playback");
    assert!(has_control(&mut phone, "Resume"));
    phone.tap("Requests");
    assert!(!phone.has("traffic-chart"));
    assert!(phone.has("performance-chart"));
    phone.tap("Frames");
    assert!(has_control(&mut phone, "Resume"));
    phone.tap("playback");
    assert!(has_control(&mut phone, "Pause"));
    phone.open_chat(&workspace);
    assert!(phone.has("performance-chart"));
    assert!(phone.bounds("performance-stats").bottom() <= phone.bounds("composer").top());
    phone.tap("hide-performance-stats");
    assert!(!phone.has("performance-stats"));
    assert!(!measuring(&mut phone));
}

#[gpui_kit::test]
fn performance_stats_open_on_the_second_four_finger_tap_even_before_pairing(cx: &mut TestAppContext) {
    let mut phone = Phone::unpaired(cx);
    let button = phone.bounds("pair").center();
    for tap in 1..=2 {
        phone
            .cx
            .update_window(phone.handle, |_, window, cx| {
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    for i in 0..4_u16 {
                        let position = button + point(px(f32::from(i) * 32.0), px(0.0));
                        let touch = TouchEvent {
                            id: TouchId(i.into()),
                            phase,
                            position,
                            predicted_position: None,
                            force: None,
                        };
                        window.dispatch_event(touch.to_platform_input(), cx);
                    }
                }
            })
            .unwrap();
        assert_eq!(phone.has("performance-stats"), tap == 2);
        assert!(phone.has("pair"));
    }
    phone.tap("hide-performance-stats");
    assert!(!measuring(&mut phone));
}

#[test]
fn performance_stats_measure_an_exchange_with_the_local_hub() {
    let daemon = crate::support::TestDaemon::new();
    let client = daemon.client();
    let hub = client_core::Hub::caught_up_on(&client);
    let watching = hub.watch_requests();
    let (round, before) = hub.network();
    let before = before.unwrap();
    assert_eq!(before.path, Some(client_core::diagnostics::Path::Loopback));
    assert!(before.rtt.is_some());
    client.device_list().unwrap();
    let (same_round, after) = hub.network();
    let after = after.unwrap();
    assert_eq!(same_round, round);
    assert!(after.received > before.received && after.sent > before.sent);
    let call = watching.completed().into_iter().find(|c| c.name == "DeviceList").unwrap();
    assert_eq!(
        call.elapsed,
        call.queued.unwrap() + call.first_byte.unwrap() + call.download.unwrap() + call.decode.unwrap()
    );
    assert!(!call.timeout && !call.retry);
}

#[gpui_kit::test]
fn performance_stats_can_pause_on_a_real_path_sample(cx: &mut TestAppContext) {
    let daemon = crate::support::TestDaemon::new();
    let mut phone = Phone::paired(cx, &daemon);
    phone.wait("the connection to catch up", |p| p.is_connected());
    phone.tap("settings");
    phone.tap("show-performance-stats");
    phone.tap("Network");
    assert!(has_control(&mut phone, "Pause"));
    phone.tap("performance-chart");
    assert!(has_control(&mut phone, "Resume"));
    phone.tap("hide-performance-stats");
    phone.tap("settings");
    phone.tap("show-performance-stats");
    assert!(!phone.has("traffic-chart"));
    assert!(has_control(&mut phone, "Pause"));
}
