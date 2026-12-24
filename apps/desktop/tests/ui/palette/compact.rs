use gpui_kit::{AppContext as _, TestAppContext, px, size};
use protocol::client::transcripts::Search;
use protocol::model::SessionStatus;
use test_hub::TestHub;

use super::made_up::{sidebar_chat, two_matching_chats};
use crate::support::{Ui, open_on_the_chat};

fn resize(ui: &mut Ui<'_>, width: f32, height: f32) {
    ui.cx.simulate_window_resize(ui.handle, size(px(width), px(height)));
    ui.frame();
}

#[gpui_kit::test]
fn back_from_a_preview_keeps_the_workspace_and_the_older_match_across_resizes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (current, other) = two_matching_chats(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &current);
    resize(&mut ui, 480.0, 760.0);
    ui.press("secondary-shift-k");
    ui.input("sidebar");
    ui.wait("both matches in the list", |ui| ui.has(("palette-choice", 1_usize)));
    assert!(!ui.has("go-to-message"));
    ui.click(("palette-choice", 1_usize));
    ui.wait("the second workspace’s preview", |ui| ui.has("go-to-message"));
    assert!(!ui.has("palette-archive"));
    ui.click("next-match");
    ui.wait("the older match", |ui| ui.has("go-to-message"));
    let previews = hub.asked().count("Transcripts.preview");
    resize(&mut ui, 700.0, 760.0);
    assert!(ui.has("palette-archive") && ui.has("go-to-message"));
    resize(&mut ui, 699.0, 760.0);
    assert!(ui.has("to-results") && ui.has("go-to-message"));
    ui.click("to-results");
    assert!(ui.has("palette-archive") && !ui.has("go-to-message"));
    ui.press("secondary-enter");
    assert!(ui.has("go-to-message"));
    ui.press("escape");
    assert!(ui.has("transcript-results"));
    assert_eq!(hub.asked().count("Transcripts.preview"), previews);
    assert_eq!(ui.active_chat(), current);
    ui.press("enter");
    ui.wait("the older prompt in the selected workspace", |ui| {
        ui.transcript()
            .is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.session_id() == &other && t.found_row() == Some(1)))
    });
}

#[gpui_kit::test]
fn editing_the_preview_query_returns_to_results_then_escape_restores_the_palette(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let chat = sidebar_chat(&hub);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    resize(&mut ui, 480.0, 620.0);
    ui.press("secondary-k");
    ui.input("side");
    ui.press("secondary-enter");
    ui.wait("the workspace list", |ui| ui.has("transcript-results"));
    resize(&mut ui, 1000.0, 620.0);
    ui.wait("the preview beside the list", |ui| ui.has("go-to-message"));
    resize(&mut ui, 480.0, 620.0);
    assert!(ui.has("transcript-results") && !ui.has("go-to-message"));
    ui.press("secondary-enter");
    assert!(ui.has("to-results"));
    ui.input("bar");
    ui.wait("the new results", |ui| ui.has("transcript-results"));
    assert_eq!(hub.asked().last_input::<(Search,)>("Transcripts.search").unwrap().0.query, "sidebar");
    ui.press("escape");
    assert!(ui.has("palette-project") && !ui.has("palette-back"));
    ui.press("secondary-enter");
    ui.wait("the original results", |ui| ui.has("transcript-results"));
    assert_eq!(hub.asked().last_input::<(Search,)>("Transcripts.search").unwrap().0.query, "side");
}

fn many_workspaces<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let project = hub.project("signals");
    for index in 0..15 {
        hub.workspace(&project, &format!("maple-{index}"));
    }
    let chat = hub.chat(&hub.workspace(&project, "oak"), SessionStatus::Idle, vec![]);
    open_on_the_chat(cx, hub, &chat)
}

#[gpui_kit::test]
fn arrow_keys_scroll_two_line_rows_and_leave_search_in_reach(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = many_workspaces(cx, &hub);
    resize(&mut ui, 480.0, 520.0);
    ui.press("secondary-k");
    ui.input("maple");
    let pinned = ("palette-choice", 16_usize);
    let position = ui.bounds(pinned);
    assert!(position.bottom() < px(520.0));
    ui.press("up");
    ui.press("up");
    assert!(ui.visible(("palette-choice", 15_usize)), "wrapping to the last workspace");
    ui.press("down");
    ui.press("down");
    for at in 1..=15_usize {
        let row = ("palette-choice", at);
        assert!(ui.visible(row), "workspace {at}");
        assert!(ui.bounds(row).bottom() <= position.top(), "workspace {at} fits above search");
        ui.press("down");
    }
    assert_eq!(ui.bounds(pinned), position);
    ui.press("down");
    assert!(ui.visible(("palette-choice", 1_usize)));
}

#[gpui_kit::test]
fn the_selection_stays_in_view_when_workspace_rows_grow_taller(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = many_workspaces(cx, &hub);
    ui.press("secondary-k");
    ui.input("maple");
    for _ in 0..9 {
        ui.press("down");
    }
    let selected = ("palette-choice", 10_usize);
    for (width, height) in [(700.0, 860.0), (699.0, 860.0), (480.0, 520.0)] {
        resize(&mut ui, width, height);
        assert!(ui.visible(selected), "at {width} by {height}");
        assert!(ui.bounds(selected).bottom() <= ui.bounds(("palette-choice", 16_usize)).top());
    }
}

#[gpui_kit::test]
fn a_long_project_name_leaves_the_archive_filter_in_reach(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let name = "network-traffic-reports-live-delivery-for-all-regions-and-data-centres";
    let project = hub.project(name);
    let chat = hub.chat(&hub.workspace(&project, "oak"), SessionStatus::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    resize(&mut ui, 480.0, 600.0);
    ui.press("secondary-k");
    ui.click("palette-project");
    ui.click_menu_item(name);
    let archive = ui.bounds("palette-archive");
    assert!(archive.right() <= px(464.0), "{archive:?}");
    assert!(ui.bounds("palette-project").right() <= archive.left());
    ui.click("palette-archive");
    ui.click_menu_item("Only archived");
    assert!(ui.shows_label("palette-archive", "Only archived"));
}

#[gpui_kit::test]
fn backing_out_while_a_message_loads_cancels_the_jump(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let chat = sidebar_chat(&hub);
    let held = hub.wire().hold_next_seven_handler("Transcripts.preview");
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    resize(&mut ui, 480.0, 620.0);
    ui.press("secondary-shift-k");
    ui.input("sidebar");
    ui.wait("the preview request", |_| held.held() == 1);
    ui.press("enter");
    assert!(ui.has("to-results"));
    ui.press("escape");
    assert!(ui.has("transcript-results"));
    assert_eq!(held.held(), 1, "the results still want their preview");
    held.let_go();
    ui.press("secondary-enter");
    ui.wait("the late preview, with no jump", |ui| ui.has("go-to-message"));
    assert_eq!(hub.asked().count("Transcripts.preview"), 1);
    ui.press("escape");
    assert!(ui.has("transcript-results"));
    ui.press("enter");
    ui.wait("the prompt", |ui| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row() == Some(1)));
}
