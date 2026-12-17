#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Pixels, ScrollDelta, TestAppContext, point, px};
use protocol::client::ClientRequest;
use protocol::model::{CompactionLine, Seq, SettledAt};
use test_hub::events::{taken, text, user_prompt};

use super::worlds::{Turns, chat_world, open_on_a_chat};
use super::{
    loaded_prompt_rows, open_the_list, prompt_rows, row_id, scrolled_to, scrolled_to_exactly, selected,
    wait_out_the_list,
};
use crate::support::{Ui, direct_source};

#[gpui_kit::test]
fn prompts_too_far_back_to_be_loaded_are_listed_and_jumped_to(cx: &mut TestAppContext) {
    // Far more events than the transcript loads to start with, so the prompts before the second aren't among them.
    let turns =
        Turns::default().prose(4, 0).turn(&["the second turn"]).compacted().messages(700).turn(&["the last turn"]);
    let (hub, chat) = chat_world(turns);
    let log = hub.events_from(&chat, Seq::default());
    let held =
        hub.wire().hold(|r| matches!(r, ClientRequest::SessionPromptList(_) | ClientRequest::SessionCompactionList(_)));
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the chat", |ui| ui.transcript().is_some());
    let transcript = ui.transcript().unwrap();
    // Each prompt is drawn where the agent took it, which the hub's prompt list names with it.
    let rows: Vec<usize> = log.iter().filter_map(|event| SettledAt::of(event).map(|_| ui.row_of(event))).collect();
    let (first, second) = (rows[0], rows[1]);
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(second).is_none()), "the second prompt isn't loaded");
    let compacted = log.iter().find(|e| CompactionLine::of(e).is_some()).unwrap();
    let dot = ui.row_of(compacted);
    ui.wait("the offscreen prompts and compaction", |ui| {
        ui.has(row_id("outline-tick", first))
            && ui.has(row_id("outline-tick", second))
            && ui.has(row_id("outline-dot", dot))
    });
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(dot).is_none()));
    assert_eq!(held.held(), 0);

    jump_to(&mut ui, second);

    ui.wait("the second prompt to load", |ui| ui.cx.read_entity(&transcript, |t, _| t.event_at(second).is_some()));
    assert_at_the_bottom(&mut ui, second, "the second prompt");
    assert!(selected(&mut ui, row_id("outline-tick", second)), "and its tick is lit");
    assert!(!ui.has("outline-list"), "the list closes, so it isn't over where it jumped to");

    jump_to(&mut ui, first);
    ui.frame();
    assert_eq!(scrolled_to_exactly(&ui), (0, px(0.0)), "and the first, from there, is at the start");
}

#[gpui_kit::test]
fn a_jump_keeps_the_selected_prompt_at_the_bottom_when_the_agent_takes_it(cx: &mut TestAppContext) {
    let (hub, mut ui, log) = open_on_a_chat(cx, Turns::default().burst("first"));
    loaded_prompt_rows(&mut ui, &log);
    let mut last = log.last().unwrap().clone();
    let following = hub.following();
    let prompt = following.send_after(&mut last, user_prompt("next"));
    let tail = ui.row_of(&prompt) + 1;
    ui.wait("waiting at the end", |ui| ui.has(row_id("outline-tick", tail)));
    jump_to(&mut ui, tail);

    following.send_after(&mut last, text("before", "The previous reply continued."));
    ui.wait("the previous reply", |ui| ui.assistant_text().contains("The previous reply continued."));
    let taken = following.send_after(&mut last, taken(prompt.seq));
    ui.wait("the prompt taken before the next reply", |ui| ui.events().iter().any(|e| e.seq == taken.seq));
    following.send_after(&mut last, text("after", "The next reply."));
    let row = ui.row_of(&taken);
    assert_ne!(row, tail);
    ui.wait("the new reply", |ui| ui.assistant_text().contains("The next reply."));
    assert_at_the_bottom(&mut ui, row, "the prompt where it was taken");
    assert!(selected(&mut ui, row_id("outline-tick", row)));
}

#[gpui_kit::test]
fn from_the_end_of_a_chat_any_prompt_with_a_screen_above_it_comes_to_the_bottom(cx: &mut TestAppContext) {
    // Long replies, so every prompt but the first few has more than a screen of chat above it.
    let turns = (0..12).fold(Turns::default(), |turns, turn| turns.prose(4, turn));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > rows[10]);

    for prompt in [11, 2, 7, 4, 9] {
        jump_to(&mut ui, rows[prompt]);
        assert_at_the_bottom(&mut ui, rows[prompt], &format!("prompt {prompt}"));
        assert!(selected(&mut ui, row_id("outline-tick", rows[prompt])), "and its tick is lit");
    }
}

#[gpui_kit::test]
fn a_prompt_on_the_first_screen_cant_come_to_the_bottom_so_the_chat_goes_to_its_start(cx: &mut TestAppContext) {
    // Short, so the first three prompts are all on the first screen.
    let short = (0..3).fold(Turns::default(), |turns, turn| turns.turn(&[&format!("short turn {turn}")]));
    let turns = (0..6).fold(short, |turns, turn| turns.prose(4, turn));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > rows[3]);

    jump_to(&mut ui, rows[1]);

    assert_eq!(scrolled_to_exactly(&ui), (0, px(0.0)), "the chat is at its start");
    assert!(last_prompt_in_sight(&mut ui, &rows) > 1, "where the prompt shows already, with more after it");
    assert!(selected(&mut ui, row_id("outline-tick", rows[1])), "and it's the one being read");
    assert!(!ui.has("outline-list"));
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(-10.0))));
    ui.bring_the_next_frame();
    let in_sight = last_prompt_in_sight(&mut ui, &rows);
    assert!(selected(&mut ui, row_id("outline-tick", rows[in_sight])), "until the chat moves, then the last in sight");
}

#[gpui_kit::test]
fn a_chat_with_one_long_turn_jumps_back_up_to_its_prompt(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, Turns::default().burst("only"));
    let rows = loaded_prompt_rows(&mut ui, &log);
    let [only] = rows[..] else { panic!("one prompt: {rows:?}") };
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > only);

    jump_to(&mut ui, only);

    // The rows before it, where the agent started, draw nothing.
    assert_eq!(
        scrolled_to_exactly(&ui),
        (0, px(0.0)),
        "the chat is at its start, since the prompt can't reach the bottom"
    );
    assert!(selected(&mut ui, row_id("outline-tick", only)), "and its tick is lit");
}

#[gpui_kit::test]
fn after_a_jump_the_list_opens_again_only_once_the_pointer_moves_over_the_ticks(cx: &mut TestAppContext) {
    let (_fake, mut ui, log) = open_on_a_chat(cx, Turns::default().turn(&["first"]).turn(&["second"]));
    let first = loaded_prompt_rows(&mut ui, &log)[0];
    open_the_list(&mut ui);

    // Where the row covers the ticks, so once the list has gone the pointer rests on them.
    let (row, ticks) = (ui.bounds(row_id("outline-prompt", first)), ui.bounds("outline"));
    let on_the_ticks = point(ticks.origin.x + px(2.0), ticks.origin.y + px(8.0));
    assert!(row.contains(&on_the_ticks), "the row covers the ticks there: {row:?} {ticks:?}");
    let offset = on_the_ticks - row.origin;
    let target = row_id("outline-prompt", first);
    ui.cx.update_window(ui.handle, |_, window, cx| window.click_at(target, offset, cx)).unwrap();
    ui.frame();
    for _ in 0..3 {
        wait_out_the_list(&mut ui);
    }
    assert!(!ui.has("outline-list"), "the list stays closed, though the pointer is on the ticks");

    open_the_list(&mut ui);
    assert!(ui.has("outline-list"), "until it moves over them");
}

#[gpui_kit::test]
fn a_compaction_too_far_back_to_be_loaded_is_marked_and_jumped_to(cx: &mut TestAppContext) {
    // Long replies, so the compaction after them has more than a screen of chat above it and can come to the bottom.
    let turns = (0..3).fold(Turns::default(), |turns, turn| turns.prose(4, turn));
    // Far more events than the transcript loads to start with.
    let turns = turns.compacted().messages(700).turn(&["the last turn"]);
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let transcript = ui.transcript().unwrap();
    let listed: Vec<_> = log.iter().filter_map(CompactionLine::of).collect();
    let [ref compaction] = listed[..] else { panic!("one compaction: {listed:?}") };
    let row = ui.row_of(log.iter().find(|event| event.seq == compaction.seq).unwrap());
    ui.wait("its dot", |ui| ui.has(row_id("outline-dot", row)));
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(row).is_none()), "the compaction isn't loaded");

    jump_to_line(&mut ui, row_id("outline-compaction", row));

    ui.wait("the compaction to load", |ui| ui.cx.read_entity(&transcript, |t, _| t.event_at(row).is_some()));
    ui.frame();
    assert_at_the_bottom(&mut ui, row, "the compaction");
    let before = prompt_rows(&ui)[2];
    assert!(selected(&mut ui, row_id("outline-tick", before)), "and the prompt before it is the one being read");
    assert!(!selected(&mut ui, row_id("outline-dot", row)), "since a compaction never is");
}

fn jump_to(ui: &mut Ui<'_>, row: usize) {
    jump_to_line(ui, row_id("outline-prompt", row));
}

fn jump_to_line(ui: &mut Ui<'_>, target: ElementId) {
    open_the_list(ui);
    for up in [true, false] {
        for _ in 0..40 {
            if ui.visible(target.clone()) {
                break;
            }
            let by = if up { px(60.0) } else { px(-60.0) };
            ui.scroll("outline-list", ScrollDelta::Pixels(point(px(0.0), by)));
        }
    }
    ui.click(target);
    // The frame after the click draws what laying the rows out found, such as the chat's end in sight.
    ui.frame();
    ui.bring_the_next_frame();
    ui.frame();
}

/// It waits first for every row above it to be laid out, since a row jumped to can load before the rows above it,
/// and a row that hasn't come isn't measured.
pub(super) fn assert_at_the_bottom(ui: &mut Ui<'_>, row: usize, what: &str) {
    ui.wait("the rows down to it to be laid out", |ui| laid_out_down_to(ui, row));
    let (end, tall) = (place_of(ui, row).1, ui.bounds("transcript").size.height);
    assert!((end - tall).abs() < px(1.0), "{what} ends {end:?} down a chat {tall:?} tall");
}

/// Which of `rows` is the last prompt in sight, with the rows' heights as the last frame measured them.
fn last_prompt_in_sight(ui: &mut Ui<'_>, rows: &[usize]) -> usize {
    let tall = ui.bounds("transcript").size.height - px(1.0);
    let (mut row, offset) = scrolled_to_exactly(ui);
    let mut down = -offset;
    while down < tall {
        down += row_height(ui, row);
        row += 1;
    }
    rows.iter().rposition(|prompt| *prompt < row).unwrap()
}

fn place_of(ui: &Ui<'_>, row: usize) -> (Pixels, Pixels) {
    let (top, offset) = scrolled_to_exactly(ui);
    let start = (top..row).map(|row| row_height(ui, row)).fold(-offset, |down, height| down + height);
    (start, start + row_height(ui, row))
}

fn laid_out_down_to(ui: &Ui<'_>, row: usize) -> bool {
    (scrolled_to(ui)..=row).all(|row| measured(ui, row).is_some())
}

fn row_height(ui: &Ui<'_>, row: usize) -> Pixels {
    measured(ui, row).unwrap()
}

fn measured(ui: &Ui<'_>, row: usize) -> Option<Pixels> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().row_height(row))
}
