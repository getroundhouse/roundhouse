#![cfg(test)]

use std::time::Duration;

use gpui_kit::{
    AppContext as _, GestureTuning, InputEvent as _, TestAppContext, TouchEvent, TouchId, TouchPhase, point, px, size,
};
use test_hub::TestHub;

use crate::support::Phone;

fn measuring(phone: &mut Phone<'_>) -> bool {
    phone.cx.update_window(phone.handle, |_, window, _| window.frame_history().is_some()).unwrap()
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
    assert!(phone.has_control("Resume"));
    let playback = phone.bounds("playback");
    phone.tap("Hub connection");
    assert!(phone.has_control("Resume"));
    assert!(phone.has("connection-destination"));
    assert!(!phone.has("performance-chart"));
    assert_eq!(phone.bounds("playback"), playback);
    assert_eq!(phone.bounds("performance-stats"), card);
    phone.tap("Requests");
    assert!(!phone.has("traffic-chart"));
    assert!(phone.has("performance-chart"));
    phone.tap("Frames");
    assert!(phone.has_control("Resume"));
    phone.tap("playback");
    assert!(phone.has_control("Pause"));
    phone.open_chat(&workspace);
    assert!(phone.has("performance-chart"));
    assert!(phone.bounds("performance-stats").bottom() <= phone.bounds("composer").top());
    phone.tap("hide-performance-stats");
    assert!(!phone.has("performance-stats"));
    assert!(!measuring(&mut phone));
}

#[gpui_kit::test]
fn a_four_finger_double_tap_toggles_performance_stats_even_before_pairing(cx: &mut TestAppContext) {
    let mut phone = Phone::unpaired(cx);
    let button = phone.bounds("pair").center();

    let tap = |phone: &mut Phone<'_>| {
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
    };

    for visible in [true, false, true] {
        tap(&mut phone);
        assert_eq!(phone.has("performance-stats"), !visible);

        tap(&mut phone);
        assert_eq!(phone.has("performance-stats"), visible);
        assert_eq!(measuring(&mut phone), visible);
        if visible {
            phone.tap("Hub connection");
            assert!(!phone.has("connection-destination"));
            assert!(!phone.has("relay-hostname"));
        }
        assert!(phone.has("pair"));
        phone.cx.executor().advance_clock(GestureTuning::default().multi_tap_interval + Duration::from_millis(1));
    }
    phone.tap("hide-performance-stats");
    assert!(!measuring(&mut phone));
}
