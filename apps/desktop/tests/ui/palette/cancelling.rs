use std::time::Duration;

use gpui_kit::{TestAppContext, point, px};
use test_hub::TestHub;

use super::made_up::sidebar_chat;
use crate::support::{Ui, open_on_the_chat};

type Leave = fn(&mut Ui<'_>);

#[gpui_kit::test]
fn leaving_transcript_search_cancels_it_before_the_dialog_has_faded(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let current = sidebar_chat(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &current);
    // Dialogs fade only as the test plays them.
    ui.allow_motion();
    let ways: [(bool, Leave); 3] = [
        (true, |ui| ui.press("secondary-k")),
        (false, |ui| ui.press("escape")),
        (false, |ui| ui.click_at(point(px(4.0), px(300.0)))),
    ];
    for (stays_open, leave) in ways {
        let finish_earlier = hub.hold_search(ui.view().hub());
        let held = hub.wire().hold_next_seven_handler("Transcripts.search");
        ui.press("secondary-shift-k");
        ui.input("sidebar");
        ui.play(Duration::from_secs(1));
        ui.wait("the palette's search", |_| held.held() == 1);

        leave(&mut ui);
        assert_eq!(ui.has_dialog(), stays_open);
        ui.wait("the abandoned search to stop", |_| held.held() == 0);
        finish_earlier();
        assert!(ui.has("palette-search"), "the palette is still there");

        if ui.has_dialog() {
            ui.press("escape");
        }
        ui.play(Duration::from_secs(1));
        assert!(!ui.has("palette-search"));
    }
    assert_eq!(hub.asked().count("Transcripts.preview"), 0);
    assert_eq!(ui.active_chat(), current);
}

#[gpui_kit::test]
fn reconnecting_refreshes_a_preview_without_carrying_over_a_pending_jump(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let current = sidebar_chat(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &current);
    let held = hub.wire().hold_next_seven_handler("Transcripts.preview");
    ui.press("secondary-shift-k");
    ui.paste_text("sidebar");
    ui.wait("the first preview", |_| held.held() == 1);
    ui.press("enter");

    let ready = ui.view().connect_directly(hub.connector_with_seven());
    ready.recv_timeout(waiting::LIMIT).expect("the new connection to catch up");
    held.let_go();
    ui.wait("a fresh preview", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().count("Transcripts.preview"), 2);
    assert!(ui.has_dialog());

    let ready = ui.view().connect_directly(hub.connector_with_seven_as("other"));
    ready.recv_timeout(waiting::LIMIT).expect("the new device to catch up");
    ui.press("enter");
    assert!(ui.has_dialog(), "the new device cannot open the previous device's preview");
    assert!(!ui.has("go-to-message"));
}
