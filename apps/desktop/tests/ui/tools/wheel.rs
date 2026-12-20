//! Which gesture goes to a block and which to the transcript is `client-transcript`'s `scroll_area`'s rule, which its
//! own tests pin, so these show only that a block in a call's body hears the wheel. Each chat is seeded on an in-memory
//! hub.

use std::time::Duration;

use client_transcript::Place;
use gpui_kit::{
    AppContext as _, ElementId, InputEvent as _, Modifiers, MouseMoveEvent, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, TouchPhase, point, px,
};
use protocol::event::EventBody;
use test_hub::events::{edit, updated};

use super::COMMAND_LINE;
use super::opening::{open_on_a_call, open_on_a_command, open_on_words_around};
use crate::support::Ui;

/// Longer than a mouse wheel's notches come apart in one spin.
const A_PAUSE: Duration = Duration::from_secs(1);
const LONG_LINE: usize = 400;

#[gpui_kit::test]
fn a_call_s_output_takes_a_gesture_that_starts_on_it_and_leaves_the_rest_to_the_transcript(cx: &mut TestAppContext) {
    let printed = Vec::from_fn(20, |n| format!("{}\n", n + 1)).concat();
    let (_fake, mut ui, command, output) = open_on_a_command(cx, "seq 1 20", &printed);
    // How far the output has scrolled in its block, which the transcript moving doesn't change.
    let scrolled_in = |ui: &mut Ui<'_>| top(ui, command.clone()) - top(ui, output.clone());
    let (start, transcript) = (scrolled_in(&mut ui), scrolled_to(&ui));

    wheel(&mut ui, &over(&output), 40.0);

    assert_ne!(scrolled_to(&ui), transcript, "at the top of the output, the wheel up scrolls the transcript");
    assert_eq!(scrolled_in(&mut ui), start, "and leaves the output at its top");

    let transcript = scrolled_to(&ui);
    wheel(&mut ui, &over(&output), -100.0);
    wheel(&mut ui, &over(&output), 40.0);

    assert_eq!(scrolled_to(&ui), transcript, "the wheel over the output leaves the transcript under it");
    assert_eq!(scrolled_in(&mut ui), start + px(60.0), "and scrolls the output");

    wheel(&mut ui, &over(&output), -1000.0);
    let end = scrolled_in(&mut ui);
    assert!(end > start, "the wheel down takes the output to its end first");
    assert_eq!(scrolled_to(&ui), transcript, "without the transcript");

    keep_turning(&mut ui, &over(&output), -40.0);

    assert_ne!(scrolled_to(&ui), transcript, "at the end of the output, the wheel down scrolls the transcript");
    assert_eq!(scrolled_in(&mut ui), end, "and leaves the output at its end");

    let transcript = scrolled_to(&ui);
    wheel(&mut ui, &over(&output), 40.0);

    assert_eq!(scrolled_in(&mut ui), end - px(40.0), "back up after a pause, the wheel scrolls the output again");
    assert_eq!(scrolled_to(&ui), transcript, "and leaves the transcript");

    let line = ui.labelled(COMMAND_LINE)[0].path().last().unwrap().clone();
    wheel(&mut ui, &line, 40.0);
    let (inside, transcript) = (scrolled_in(&mut ui), scrolled_to(&ui));

    keep_turning(&mut ui, &over(&output), 30.0);

    assert_ne!(scrolled_to(&ui), transcript, "a spin that starts on the transcript scrolls it on over the output");
    assert_eq!(scrolled_in(&mut ui), inside, "and leaves the output where it was");

    let transcript = scrolled_to(&ui);
    wheel(&mut ui, &over(&output), 30.0);

    assert_eq!(scrolled_in(&mut ui), inside - px(30.0), "after a pause, the wheel scrolls the output");
    assert_eq!(scrolled_to(&ui), transcript, "and not the transcript");

    // Down to the end of the output, so a swipe up has the output to scroll and the transcript to carry on into.
    wheel(&mut ui, &over(&output), -1000.0);
    swipe(&mut ui, &over(&output), TouchPhase::Started, 40.0);
    swipe(&mut ui, &over(&output), TouchPhase::Moved, 1000.0);
    swipe(&mut ui, &over(&output), TouchPhase::Ended, 0.0);
    let transcript = scrolled_to(&ui);
    assert_eq!(scrolled_in(&mut ui), start, "a swipe takes the output back to its top");

    swipe(&mut ui, &over(&output), TouchPhase::Moved, 60.0);
    swipe(&mut ui, &over(&output), TouchPhase::Moved, 60.0);

    assert_eq!(scrolled_to(&ui), transcript, "the fling it leaves stops there, without carrying the transcript on");
    assert_eq!(scrolled_in(&mut ui), start, "and leaves the output at its top");

    swipe(&mut ui, &over(&output), TouchPhase::Started, 40.0);

    assert_ne!(scrolled_to(&ui), transcript, "touching again, the swipe scrolls the transcript");
}

#[gpui_kit::test]
fn a_line_too_long_for_its_block_scrolls_sideways_to_its_end(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_call(cx, edited(20, LONG_LINE), "Edit");
    let lines = ui.shown("file/").remove(0);
    let (start, transcript) = (ui.bounds(lines.clone()).origin, scrolled_to(&ui));
    let at = ui.bounds(over(&lines)).center();
    let above = point(at.x, ui.bounds(over(&lines)).top() - px(4.0));

    // Sideways from the start, so the block hears it as sideways, and decides by what the gesture went to.
    turn_at(&mut ui, above, point(px(-40.0), px(0.0)));
    point_to(&mut ui, at);
    keep_turning_at(&mut ui, at, point(px(-40.0), px(0.0)));

    assert_eq!(ui.bounds(lines.clone()).origin, start, "a swipe that started on the transcript passes over the block");

    turn_at(&mut ui, at, point(px(-100.0), px(0.0)));

    assert_eq!(ui.bounds(lines.clone()).origin, start - point(px(100.0), px(0.0)), "a sideways swipe moves along");
    assert_eq!(scrolled_to(&ui), transcript, "and leaves the transcript");

    turn_at(&mut ui, at, point(px(0.0), px(-40.0)));

    assert_eq!(ui.bounds(lines.clone()).origin, start - point(px(100.0), px(40.0)), "the wheel down still scrolls");
    assert_eq!(scrolled_to(&ui), transcript, "the block, and not the transcript");

    keep_turning_at(&mut ui, at, point(px(30.0), px(-4.0)));

    assert_eq!(ui.bounds(lines.clone()).origin, start - point(px(100.0), px(44.0)), "a wobble doesn't drift it");

    turn_at(&mut ui, at, point(px(-100_000.0), px(0.0)));
    let (end, edge) = (ui.bounds(lines.clone()).right(), ui.bounds(over(&lines)).right());
    assert!(
        (end - edge).abs() < px(1.0),
        "it goes to the end of the longest line: {end:?}, at the block's edge {edge:?}"
    );

    turn_at(&mut ui, at, point(px(-100.0), px(0.0)));

    assert_eq!(ui.bounds(lines).right(), end, "and stops there");
}

#[gpui_kit::test]
fn an_edit_s_diff_stays_while_the_pointer_is_on_it_and_scrolls(cx: &mut TestAppContext) {
    // Enough words first that the transcript itself could scroll, then a diff longer and wider than its preview.
    let (_fake, mut ui) = open_on_words_around(cx, edited(20, LONG_LINE));
    let edit = ui.labelled("Edit")[0].path().last().unwrap().clone();
    let chip = ui.shown("call-file/").remove(0);
    ui.hover(chip.clone());
    ui.wait_out_a_tooltip();
    let preview = ui.bounds("edit-preview");
    let filename = ui.bounds(chip);
    assert_eq!(preview.left(), filename.right() + px(8.0), "near the top the card sits beside the chip");

    let row = ui.bounds(edit);
    point_to(&mut ui, point(row.left() + px(12.0), row.center().y));
    ui.wait_out_a_tooltip();
    assert_eq!(ui.bounds("edit-preview"), preview, "moving along the row keeps the same preview");

    ui.hover("edit-preview");
    ui.wait_out_a_tooltip();

    assert!(ui.visible("edit-preview"), "the diff stays while the pointer is on it");
    let (lines, transcript) = (ui.bounds("edit-preview-lines").origin, scrolled_to(&ui));
    let over = ui.bounds("edit-preview").center();
    turn_at(&mut ui, over, point(px(0.0), px(-100.0)));
    keep_turning_at(&mut ui, over, point(px(0.0), px(40.0)));
    assert_eq!(scrolled_to(&ui), transcript, "the wheel over the diff leaves the transcript under it");
    assert_eq!(ui.bounds("edit-preview-lines").origin, lines - point(px(0.0), px(60.0)), "and scrolls the diff");
    turn_at(&mut ui, over, point(px(-100.0), px(0.0)));
    assert_eq!(ui.bounds("edit-preview-lines").origin, lines - point(px(100.0), px(60.0)), "and sideways");

    ui.hover("new-tab");
    ui.wait_out_a_tooltip();

    assert!(!ui.visible("edit-preview"), "the diff goes once the pointer leaves it");
}

/// An edit as the hub records the fake agent's `edit:LINES:WIDTH`: without a patch, so the edit is drawn from what it
/// replaced.
fn edited(lines: usize, width: usize) -> Vec<EventBody> {
    let line = |word: &str, n: usize| {
        let mut line = format!("{word} line {n}");
        while line.len() < width {
            line.push_str(" and so on");
        }
        line
    };
    let text = |word: &str| Vec::from_fn(lines, |n| line(word, n + 1)).join("\n");
    let path = "/workspaces/ledger/notes.txt";
    vec![edit("msg-edit", "toolu-edit", path, &text("old"), &text("new")), updated("toolu-edit", path)]
}

/// The output's scroll area, so the pointer is over what can be seen of it however tall or wide it is.
fn over(output: &ElementId) -> ElementId {
    ElementId::from((ElementId::from((output.clone(), "scroll")), "area"))
}

/// Down the page when `y` is negative.
fn wheel(ui: &mut Ui<'_>, id: &ElementId, y: f32) {
    ui.cx.executor().advance_clock(A_PAUSE);
    keep_turning(ui, id, y);
}

fn keep_turning(ui: &mut Ui<'_>, id: &ElementId, y: f32) {
    ui.scroll(id.clone(), ScrollDelta::Pixels(point(px(0.0), px(y))));
}

/// The fling the fingers leave is what GPUI calls moving too.
fn swipe(ui: &mut Ui<'_>, id: &ElementId, phase: TouchPhase, y: f32) {
    ui.hover(id.clone());
    let position = ui.bounds(id.clone()).center();
    ui.send(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.0), px(y))),
        touch_phase: phase,
        ..ScrollEvent::default()
    });
}

/// A wide element's middle can be far outside what shows of it, so the pointer goes where it's told. It's there before
/// the pause, so what was under it before doesn't open a preview that covers `at`.
fn turn_at(ui: &mut Ui<'_>, at: Point<Pixels>, delta: Point<Pixels>) {
    point_to(ui, at);
    ui.cx.executor().advance_clock(A_PAUSE);
    keep_turning_at(ui, at, delta);
}

fn point_to(ui: &mut Ui<'_>, at: Point<Pixels>) {
    let moved = MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() };
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(moved.to_platform_input(), cx)).unwrap();
    ui.frame();
}

fn keep_turning_at(ui: &mut Ui<'_>, at: Point<Pixels>, delta: Point<Pixels>) {
    ui.send(ScrollEvent { position: at, delta: ScrollDelta::Pixels(delta), ..ScrollEvent::default() });
}

fn top(ui: &mut Ui<'_>, id: impl Into<ElementId>) -> Pixels {
    ui.bounds(id).top()
}

fn scrolled_to(ui: &Ui<'_>) -> Place {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().top())
}
