#![cfg(test)]

use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Pixels, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::event::{ChatEvent, CompactedBy, CompactionOutcome, EventBody};
use test_hub::Turn;
use test_hub::events::{finished_turn, text, user_prompt};

use super::worlds::{Turns, chat_world, open_on, open_on_a_chat};
use crate::support::Ui;

const LONGER_THAN_THE_LIST_WAITS: Duration = Duration::from_secs(1);

fn two_turns_the_first_long() -> Turns {
    Turns::default().burst("first").turn(&["second"])
}

#[gpui_kit::test]
fn the_wheel_over_the_ticks_scrolls_the_chat_and_the_lit_tick_follows(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, two_turns_the_first_long());
    let rows = loaded_prompt_rows(&mut ui, &log);
    let [first, second] = rows[..] else { panic!("two prompts: {rows:?}") };
    ui.wait("the end of the chat", |ui| ui.transcript().is_some_and(|_| scrolled_to(ui) > first));
    assert!(selected(&mut ui, row_id("outline-tick", second)), "at the end, the last prompt is lit");

    ui.scroll("outline", ScrollDelta::Pixels(point(px(0.0), px(100_000.0))));
    // The ticks go by the rows as the last frame laid them out, so they're right in the frame after.
    ui.bring_the_next_frame();

    assert_eq!(scrolled_to(&ui), 0, "the chat scrolls to its start");
    assert!(selected(&mut ui, row_id("outline-tick", first)), "and the first prompt is lit");
    assert!(!selected(&mut ui, row_id("outline-tick", second)));

    ui.click(row_id("outline-tick", second));
    ui.bring_the_next_frame();
    super::jumps::assert_at_the_bottom(&mut ui, second, "clicking a tick while the scrollbar shows");
}

/// A trackpad's wheel doesn't move the pointer, so a pointer on the ticks rests there as long as it turns.
#[gpui_kit::test]
fn the_wheel_over_the_ticks_goes_on_scrolling_the_chat_rather_than_opening_the_list(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, two_turns_the_first_long());
    let first = loaded_prompt_rows(&mut ui, &log)[0];
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > first);
    let end = scrolled_to_exactly(&ui);
    let up = ScrollDelta::Pixels(point(px(0.0), px(300.0)));

    ui.scroll("outline", up);
    wait_out_the_list(&mut ui);
    let partway = scrolled_to_exactly(&ui);
    ui.scroll("outline", up);
    wait_out_the_list(&mut ui);

    assert!(!ui.has("outline-list"), "the list stays closed");
    let now = scrolled_to_exactly(&ui);
    assert!(now < partway && partway < end, "and the wheel goes on scrolling the chat: {end:?} {partway:?} {now:?}");
    open_the_list(&mut ui);
    assert!(ui.has("outline-list"), "until the pointer moves over the ticks");
}

#[gpui_kit::test]
fn the_wheel_over_the_list_scrolls_the_list_and_not_the_chat(cx: &mut TestAppContext) {
    // More than the list has room for, and long enough that the chat can move.
    let turns = (0..16).fold(Turns::default(), |turns, turn| turns.prose(2, turn));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let first = row_id("outline-prompt", loaded_prompt_rows(&mut ui, &log)[0]);
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > 0);
    open_the_list(&mut ui);
    let chat = scrolled_to(&ui);
    assert!(!ui.visible(first.clone()), "the list opens at its end");

    ui.scroll("outline-list", ScrollDelta::Pixels(point(px(0.0), px(100_000.0))));

    assert!(ui.visible(first), "the list scrolls to its start");
    assert_eq!(scrolled_to(&ui), chat, "and the chat under it stays where it was");
}

/// Each is delivered as a live chat event while the window watches.
#[gpui_kit::test]
fn a_prompt_or_a_compaction_recorded_while_the_chat_shows_joins_its_outline(cx: &mut TestAppContext) {
    let (hub, chat) = chat_world(Turns::default().turn(&["first"]).turn(&["second"]));
    let following = hub.following();
    let (_hub, mut ui, log) = open_on(cx, hub, &chat);
    loaded_prompt_rows(&mut ui, &log);
    open_the_list(&mut ui);
    let before = ui.bounds("outline-list");
    let mut last = log.last().unwrap().clone();
    let asked = following.send_after(&mut last, user_prompt("say:third"));
    following.send_after(&mut last, EventBody::PromptTaken { prompt: asked.seq });
    following.send_after(&mut last, text("msg-third", "third"));
    following.send_after(&mut last, finished_turn(12, 0.04));

    ui.wait("the third reply", |ui| ui.assistant_text().contains("third"));
    let [_, _, third] = prompt_rows(&ui)[..] else { panic!("three prompts: {:?}", prompt_rows(&ui)) };
    let third = row_id("outline-prompt", third);
    ui.wait("the third prompt to join the list", |ui| ui.has(third.clone()));
    assert!(ui.visible(third), "a prompt: it shows");
    let after = ui.bounds("outline-list");
    assert_eq!(before, after, "new prompts leave the pane in place");
    ui.hover("new-tab");
    wait_out_the_list(&mut ui);
    assert!(!ui.has("outline-list"), "a compaction: the list has gone, so the ticks show");

    let asked_compact =
        following.send_after(&mut last, EventBody::CompactionAsked { client_msg_id: None, keeping: None });
    let outcome = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: Some(226_869),
        after_tokens: Some(9_009),
        took_ms: Some(51_558),
        summary: Some("The summary".to_string()),
    };
    let event = following
        .send_after(&mut last, EventBody::AgentCompacted { asked: Some(asked_compact.seq), keeping: None, outcome });
    let mut ended = finished_turn(52, 0.0);
    if let EventBody::TurnEnded { only_compacted, .. } = &mut ended {
        *only_compacted = true;
    }
    following.send_after(&mut last, ended);

    let transcript = ui.transcript().unwrap();
    let follows = |ui: &mut Ui| ui.cx.read_entity(&transcript, |t, _| t.event_row(&event).is_some());
    ui.wait("the chat to have the compaction", follows);
    let row = ui.row_of(&event);
    ui.wait("the compaction's dot", |ui| ui.has(row_id("outline-dot", row)));
    let last = row_id("outline-tick", *prompt_rows(&ui).last().unwrap());
    let (tick, dot) = (ui.bounds(last), ui.bounds(row_id("outline-dot", row)));
    assert!(dot.top() >= tick.bottom(), "a compaction: under the prompt it came after: {tick:?} {dot:?}");
}

#[gpui_kit::test]
fn the_ticks_stay_at_the_top_while_the_prompts_use_the_whole_pane(cx: &mut TestAppContext) {
    // More than the list has room for.
    let turns = (0..16).fold(Turns::default(), |turns, turn| turns.turn(&[&format!("turn {turn}")]));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    let (first, last) = (rows[0], rows[rows.len() - 1]);

    let rail = ui.bounds("outline");
    let pane = ui.bounds("transcript");
    assert_eq!(rail.top(), pane.top() + look::Space::XLarge.size());
    ui.hover(row_id("outline-tick", last));
    wait_out_the_list(&mut ui);

    assert!(selected(&mut ui, row_id("outline-prompt", last)), "at the end, the last prompt is the one being read");
    assert!(ui.visible(row_id("outline-prompt", last)), "and the list shows it");
    assert!(!ui.visible(row_id("outline-prompt", first)), "rather than its start");
    assert_eq!(ui.bounds("outline"), rail);
    let bubble = ui.bounds(row_id("outline-prompt", last));
    assert!(bubble.bottom() <= pane.bottom() && bubble.top() > pane.center().y);
    assert!(bubble.center().y > rail.bottom());
    ui.hover(row_id("outline-tick", rows[3]));
    wait_out_the_list(&mut ui);
    let earlier = ui.bounds(row_id("outline-prompt", rows[3]));
    assert!(earlier.top() >= pane.top() && earlier.bottom() < pane.center().y);

    let prompt = row_id("outline-prompt", rows[5]);
    let target = ui.bounds(prompt.clone());
    ui.hover(prompt.clone());
    wait_out_the_list(&mut ui);
    assert_eq!(ui.bounds(prompt.clone()), target);
    assert!(selected(&mut ui, prompt.clone()));
    ui.click(prompt);
    ui.bring_the_next_frame();
    assert!(!ui.has("outline-list"));
    assert!(selected(&mut ui, row_id("outline-tick", rows[5])));
}

#[gpui_kit::test]
fn moving_from_the_ticks_to_a_prompt_keeps_the_bubbles_still(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, two_turns_the_first_long());
    let first = loaded_prompt_rows(&mut ui, &log)[0];
    let prompt = row_id("outline-prompt", first);
    let tick = row_id("outline-tick", first);
    let before = scrolled_to_exactly(&ui);
    open_the_list(&mut ui);
    let bubble = ui.bounds(prompt.clone());
    assert!(ui.visible(tick.clone()));
    assert_eq!(ui.bounds("outline-list"), ui.bounds("transcript"));
    ui.hover(prompt.clone());
    wait_out_the_list(&mut ui);
    assert_eq!(ui.bounds(prompt.clone()), bubble);
    assert!(selected(&mut ui, prompt));
    assert!(selected(&mut ui, tick));
    ui.hover("new-tab");
    wait_out_the_list(&mut ui);
    assert!(!ui.has("outline-list"));
    assert_eq!(scrolled_to_exactly(&ui), before);
}

#[gpui_kit::test]
fn escaping_after_browsing_returns_to_the_exact_reading_position(cx: &mut TestAppContext) {
    let turns = (0..20).fold(Turns::default(), |turns, turn| turns.prose(2, turn));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    loaded_prompt_rows(&mut ui, &log);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(313.0))));
    ui.bring_the_next_frame();
    let before = scrolled_to_exactly(&ui);
    open_the_list(&mut ui);
    ui.scroll("outline-list", ScrollDelta::Pixels(point(px(0.0), px(600.0))));
    ui.press("escape");
    wait_out_the_list(&mut ui);
    assert!(!ui.has("outline-list"));
    assert_eq!(scrolled_to_exactly(&ui), before);
}

#[gpui_kit::test]
fn a_list_left_open_in_a_chat_that_stopped_showing_is_closed_when_it_shows_again(cx: &mut TestAppContext) {
    let (hub, chat) = chat_world(Turns::default().turn(&["first"]).turn(&["second"]));
    let workspace = hub.meta(&chat).workspace_id;
    let other = hub.chat(&workspace, Turn::Idle, Vec::new());
    let (_hub, mut ui, _) = open_on(cx, hub, &chat);
    ui.wait("the first chat", |ui| ui.has("outline"));
    open_the_list(&mut ui);

    // Without the pointer or a key, as when another client closes the chat, so the list never sees the pointer go.
    ui.activate_chat(&other);
    ui.wait("the second chat", |ui| !ui.has("outline"));
    ui.hover("new-tab");
    ui.activate_chat(&chat);
    ui.wait("the first chat again", |ui| ui.has("outline"));
    wait_out_the_list(&mut ui);

    assert!(!ui.has("outline-list"));
}

/// The list opens once the pointer moves over the ticks.
#[gpui_kit::test]
fn a_lone_tick_is_as_easy_to_rest_on_as_three(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, Turns::default().turn(&["only"]));
    let only = row_id("outline-tick", loaded_prompt_rows(&mut ui, &log)[0]);
    let (ticks, tick) = (ui.bounds("outline"), ui.bounds(only));
    assert!(ticks.size.height >= tick.size.height * 3.0, "three ticks tall: {ticks:?} {tick:?}");
    assert!(tick.contains(&ticks.center()), "the single tick stays centred");

    open_the_list(&mut ui);

    assert!(ui.has("outline-list"));
}

pub(super) fn open_the_list(ui: &mut Ui<'_>) {
    ui.hover("outline");
    wait_out_the_list(ui);
    ui.wait("the list", |ui| ui.has("outline-list"));
}

pub(super) fn wait_out_the_list(ui: &mut Ui<'_>) {
    ui.cx.executor().advance_clock(LONGER_THAN_THE_LIST_WAITS);
    ui.frame();
}

/// The row of the last event that took or dropped it, which is where the agent read it.
pub(super) fn prompt_rows(ui: &Ui<'_>) -> Vec<usize> {
    let Some(transcript) = ui.transcript() else { return Vec::new() };
    ui.cx.read_entity(&transcript, |t, _| {
        t.log()
            .loaded_items()
            .iter()
            .filter(|i| matches!(i.body, protocol::client::reader::Body::UserPrompt { .. }))
            .map(|i| t.log().item_row(i.order.id).unwrap())
            .collect()
    })
}

pub(super) fn loaded_prompt_rows(ui: &mut Ui<'_>, log: &[ChatEvent]) -> Vec<usize> {
    let transcript = ui.transcript().unwrap();
    let through = log.last().unwrap().seq;
    let count = log.iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count();
    ui.wait("the outline and the saved prompts", |ui| {
        ui.has("outline")
            && ui.cx.read_entity(&transcript, |t, _| {
                t.window_ready() && t.log().through() >= through && t.log().outline_ready()
            })
            && prompt_rows(ui).len() == count
    });
    prompt_rows(ui)
}

pub(super) fn row_id(part: &str, row: usize) -> ElementId {
    SharedString::from(format!("{part}/{row}")).into()
}

pub(super) fn selected(ui: &mut Ui<'_>, id: ElementId) -> bool {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find(id).selected() == Some(true)).unwrap()
}

pub(super) fn scrolled_to(ui: &Ui<'_>) -> usize {
    scrolled_to_exactly(ui).0
}

pub(super) fn scrolled_to_exactly(ui: &Ui<'_>) -> (usize, Pixels) {
    let top = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().top());
    (top.row, top.offset)
}

#[gpui_kit::test]
fn the_wheel_on_the_open_ticks_moves_the_marks_past_the_pointer(cx: &mut TestAppContext) {
    let turns = (0..30).fold(Turns::default(), |turns, i| turns.turn(&[&format!("turn {i}")]));
    let (_hub, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    let before = scrolled_to_exactly(&ui);
    open_the_list(&mut ui);
    let here = ui.bounds("outline").center();
    ui.scroll("outline", ScrollDelta::Pixels(point(px(0.0), px(108.0))));
    let earlier = row_id("outline-tick", rows[20]);
    assert!(selected(&mut ui, earlier.clone()));
    assert!(ui.bounds(earlier).contains(&here));
    assert_eq!(scrolled_to_exactly(&ui), before);
    ui.hover("new-tab");
    wait_out_the_list(&mut ui);
    assert_eq!(scrolled_to_exactly(&ui), before);
}

#[gpui_kit::test]
fn a_short_outline_folds_once_and_stays_still_while_skimming(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, two_turns_the_first_long());
    let rows = loaded_prompt_rows(&mut ui, &log);
    let first = row_id("outline-prompt", rows[0]);
    let first_tick = row_id("outline-tick", rows[0]);
    let before = scrolled_to_exactly(&ui);
    ui.allow_motion();
    ui.hover(first_tick.clone());
    ui.play(Duration::from_millis(155));
    ui.play(look::motion::LIFT / 2);
    let midway = ui.bounds(first.clone()).center().y;
    ui.play(look::motion::LIFT / 2);
    let at = ui.bounds(first.clone()).center().y;
    assert!(midway < at, "the earlier prompt comes down into view");
    let second = row_id("outline-prompt", rows[1]);
    let below = ui.bounds(second.clone());
    assert!(below.top() > at && below.bottom() < ui.bounds("transcript").bottom());
    ui.hover(row_id("outline-tick", rows[1]));
    ui.play(Duration::from_millis(24));
    assert_eq!(ui.bounds(first).center().y, at);
    assert_eq!(ui.bounds(second.clone()), below);
    assert!(selected(&mut ui, second));
    ui.hover("new-tab");
    ui.play(Duration::from_millis(210));
    ui.play(look::motion::LIFT);
    assert!(!ui.has("outline-list"));
    assert_eq!(scrolled_to_exactly(&ui), before);
}
