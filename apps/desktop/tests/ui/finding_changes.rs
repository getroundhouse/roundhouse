#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::reader::{Hit, ItemId, Matches, Order};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{command, printed, text, within};

use crate::finding::{FRAME, find};
use crate::support::{Ui, one_chat, open_on_the_chat};

const FIND: &str = "Transcripts.find";

fn open(cx: &mut TestAppContext, events: Vec<EventBody>) -> (Ui<'_>, TestHub, SessionEvent) {
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let last = hub.events_from(&chat, Seq::FIRST).pop().unwrap();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    wait_for(&mut ui, &last);
    (ui, hub, last)
}

fn wait_for(ui: &mut Ui<'_>, last: &SessionEvent) {
    let transcript = ui.transcript().unwrap();
    ui.wait("the live transcript", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.log().through() >= last.seq && t.window_ready())
    });
}

fn says(ui: &Ui<'_>) -> String {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.find_says().unwrap_or_default())
}

fn row(ui: &Ui<'_>) -> Option<usize> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row())
}

fn long_chat() -> Vec<EventBody> {
    let mut events = vec![command("m", "call", "ls", None)];
    events.extend((0..300).map(|i| text(&format!("m{i}"), "unrelated")));
    events
}

#[gpui_kit::test]
fn a_late_result_before_the_selection_and_a_new_reply_after_it_wait_for_the_next_step(cx: &mut TestAppContext) {
    let mut events = long_chat();
    events.push(text("last", "signal signal"));
    let (mut ui, hub, mut last) = open(cx, events);
    find(&mut ui, "signal");
    ui.wait("the first signal", |ui| says(ui) == "1 of 2");
    ui.press("enter");
    assert_eq!(says(&ui), "2 of 2");
    let selected = row(&ui);
    let following = hub.following();
    following.send_after(&mut last, printed("call", "signal"));
    following.send_after(&mut last, text("next", "signal"));
    wait_for(&mut ui, &last);
    ui.settle(FRAME);
    assert_eq!(says(&ui), "2 of 2");
    assert_eq!(row(&ui), selected);
    assert_eq!(hub.asked().count(FIND), 1);

    ui.press("secondary-g");
    ui.wait("the new reply", |ui| says(ui) == "4 of 4");
    assert_eq!(row(&ui), Some(ui.row_of(&last)));
    following.send_after(&mut last, text("another", "signal"));
    wait_for(&mut ui, &last);
    ui.press("shift-enter");
    ui.wait("back to the second signal", |ui| says(ui) == "3 of 5");
    assert_eq!(row(&ui), selected);
    assert_eq!(hub.asked().count(FIND), 3);

    following.send_after(&mut last, within("child", text("other", "signal")));
    wait_for(&mut ui, &last);
    ui.press("secondary-shift-g");
    assert_eq!(says(&ui), "2 of 5");
    assert_eq!(hub.asked().count(FIND), 3);
}

#[gpui_kit::test]
fn both_arrows_can_refresh_an_empty_count_and_repeated_steps_share_a_count(cx: &mut TestAppContext) {
    let (mut ui, hub, mut last) = open(cx, long_chat());
    find(&mut ui, "signal");
    ui.wait("the empty count", |ui| says(ui) == "No matches");
    assert!(ui.off("find-next"));
    let held = hub.wire().hold_seven_requests(FIND);
    hub.following().send_after(&mut last, text("later", "signal signal signal"));
    wait_for(&mut ui, &last);
    assert_eq!(says(&ui), "No matches");
    assert!(!ui.off("find-next") && !ui.off("find-previous"));
    assert_eq!(hub.asked().count(FIND), 1);

    ui.click("find-previous");
    ui.wait("a refresh", |_| held.held() == 1);
    ui.press("shift-enter");
    ui.click("find-next");
    held.let_go();
    ui.wait("the last match", |ui| says(ui) == "3 of 3");
    assert_eq!(hub.asked().count(FIND), 2);
}

#[gpui_kit::test]
fn a_local_search_keeps_its_count_until_the_reader_steps(cx: &mut TestAppContext) {
    let (mut ui, hub, mut last) = open(cx, vec![text("first", "signal")]);
    find(&mut ui, "signal");
    assert_eq!(says(&ui), "1 of 1");
    hub.following().send_after(&mut last, text("second", "signal"));
    wait_for(&mut ui, &last);
    assert_eq!(says(&ui), "1 of 1");
    ui.press("enter");
    assert_eq!(says(&ui), "2 of 2");
    find(&mut ui, "z");
    hub.following().send_after(&mut last, text("third", "zebra zebra"));
    wait_for(&mut ui, &last);
    assert_eq!(says(&ui), "No matches");
    ui.click("find-next");
    assert_eq!(says(&ui), "1 of 2");
    assert_eq!(hub.asked().count(FIND), 0);
}

#[gpui_kit::test]
fn steps_during_the_first_count_include_changes_already_in_that_snapshot(cx: &mut TestAppContext) {
    let mut events = long_chat();
    events.push(text("last", "signal signal"));
    let (mut ui, hub, mut last) = open(cx, events);
    let held = hub.wire().hold_seven_requests(FIND);
    find(&mut ui, "signal");
    ui.wait("a provisional match", |ui| held.held() == 1 && says(ui) == "1 of 2…");
    ui.press("enter");
    assert_eq!(says(&ui), "2 of 2…");
    hub.following().send_after(&mut last, printed("call", "signal"));
    wait_for(&mut ui, &last);
    assert_eq!(says(&ui), "2 of 2…");
    ui.press("enter");
    assert_eq!(says(&ui), "1 of 2…");
    held.let_go();
    ui.wait("wrap to the late result", |ui| says(ui) == "1 of 3");
    ui.press("enter");
    assert_eq!(says(&ui), "2 of 3");
    assert_eq!(hub.asked().count(FIND), 1);
}

#[gpui_kit::test]
fn a_failed_count_says_what_was_loaded_and_the_next_step_tries_again(cx: &mut TestAppContext) {
    let (mut ui, hub, _) = open(cx, long_chat());
    hub.wire().omit_next_seven(FIND);
    find(&mut ui, "absent");
    ui.wait("only the loaded rows were searched", |ui| says(ui) == "No matches loaded");
    assert!(!ui.off("find-next"));
    ui.click("find-next");
    ui.wait("the whole chat was searched", |ui| says(ui) == "No matches");
    assert_eq!(hub.asked().count(FIND), 2);
}

#[gpui_kit::test]
fn a_step_joins_one_refresh_even_when_another_reply_arrives_during_it(cx: &mut TestAppContext) {
    let (mut ui, hub, mut last) = open(cx, long_chat());
    let first = hub.wire().hold_seven_replies(FIND, Matches::Found { through: last.seq, hits: vec![] });
    find(&mut ui, "signal");
    ui.wait("the first count", |_| first.held() == 1);
    ui.press("enter");
    hub.following().send_after(&mut last, text("one", "signal signal signal"));
    wait_for(&mut ui, &last);
    let order = Order { position: last.place, id: ItemId { seq: last.seq, member: 0 } };
    let hits = vec![Hit { order, count: 3, title: None, output: None }];
    let refresh = hub.wire().hold_seven_replies(FIND, Matches::Found { through: last.seq, hits });
    ui.press("enter");
    first.let_go();
    ui.wait("the step requested a refresh", |_| refresh.held() == 1);
    hub.following().send_after(&mut last, text("two", "signal"));
    wait_for(&mut ui, &last);
    ui.press("shift-enter");
    refresh.let_go();
    ui.wait("the three steps on the refreshed count", |ui| says(ui) == "1 of 3");
    assert_eq!(hub.asked().count(FIND), 2);
    ui.press("shift-enter");
    ui.wait("the next step includes the later arrival", |ui| says(ui) == "4 of 4");
    assert_eq!(hub.asked().count(FIND), 3);
}

#[gpui_kit::test]
fn replacing_and_closing_a_query_discard_late_answers(cx: &mut TestAppContext) {
    let (mut ui, hub, last) = open(cx, long_chat());
    let empty = Matches::Found { through: last.seq, hits: vec![] };
    let first = hub.wire().hold_seven_replies(FIND, empty);
    find(&mut ui, "signal");
    ui.wait("the first count", |_| first.held() == 1);
    find(&mut ui, "unrelated");
    ui.wait("the second count", |_| first.held() == 2);
    ui.press("escape");
    assert!(!ui.has("find-bar"));
    first.let_go();
    find(&mut ui, "unrelated");
    ui.wait("a fresh count", |ui| says(ui).ends_with("of 300"));
    assert_eq!(hub.asked().count(FIND), 3);
}

#[gpui_kit::test]
fn a_late_output_during_the_count_waits_for_the_first_step(cx: &mut TestAppContext) {
    let (mut ui, hub, mut last) = open(cx, long_chat());
    let held = hub.wire().hold_seven_replies(FIND, Matches::Found { through: last.seq, hits: vec![] });
    find(&mut ui, "signal");
    ui.wait("the original snapshot", |_| held.held() == 1);
    hub.following().send_after(&mut last, printed("call", "signal"));
    wait_for(&mut ui, &last);
    held.let_go();
    ui.wait("the original empty count", |ui| says(ui) == "No matches");
    ui.settle(FRAME);
    assert_eq!(hub.asked().count(FIND), 1);
    assert!(!ui.off("find-previous"));
    ui.press("shift-enter");
    ui.wait("the output on the earlier call", |ui| says(ui) == "1 of 1" && row(ui) == Some(0));
    assert_eq!(hub.asked().count(FIND), 2);
}
