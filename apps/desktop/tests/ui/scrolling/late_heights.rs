//! A text over 4 KB is parsed on another thread and has no height until that's done.

use client_transcript::{Place, Transcript};
use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::{AppContext as _, Entity, Pixels, ScrollDelta, TestAppContext, point, px};
use protocol::capability::calls::Call;
use protocol::event::{About, ContentBlock, EventBody, SessionEvent};
use protocol::fixtures::{ApprovalRequest, approval_request, approve_plan, decided, plan as asking_for};
use test_hub::events::{said, text, thought, typed_call};

use super::{A_FRAME, just_over_4_kb, open_on_a_chat, turns, wait_for_the_list_to_settle};
use crate::support::Ui;

/// About what a trackpad sends at once.
const STEP: Pixels = px(40.0);

/// Shown open as "Always expand thinking" has it, so its parse lands as it scrolls in at the top of the window.
#[gpui_kit::test]
fn scrolling_up_into_a_long_open_thought_moves_as_far_as_the_wheel_turns(cx: &mut TestAppContext) {
    let (_fake, mut ui, newest) = open_on_a_chat(cx, a_long_thought_then(&taller_than_the_window()));
    let transcript = ui.transcript().unwrap();
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    settle_at(&mut ui, &newest);
    let thought = thought_row(&ui, &transcript);
    assert!(ui.cx.read_entity(&transcript, |t, _| t.list().top().row) > thought, "the thought starts out of sight");

    let steps = steps_up_to_the_start(&mut ui, &transcript);

    each_went_as_far_as_the_wheel(&steps);
}

#[gpui_kit::test]
fn a_long_thought_opened_again_has_its_height_at_once(cx: &mut TestAppContext) {
    let (_fake, mut ui, newest) = open_on_a_chat(cx, a_long_thought_then("the end"));
    let transcript = ui.transcript().unwrap();
    let thought = thought_row(&ui, &transcript);
    let height = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().row_height(thought));
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    settle_at(&mut ui, &newest);
    let opened = height(&ui);
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(false, cx));
    settle_at(&mut ui, &newest);

    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    // With nothing else let run, so a text parsed on another thread wouldn't be in yet.
    ui.redraw();

    assert_eq!(height(&ui), opened, "it's as tall as it was");
    assert!(ui.cx.read_entity(&transcript, |t, _| t.long_texts_parsed()), "with nothing parsed again");
}

/// A plan is drawn in an approval's card, a row unlike a reply's.
#[gpui_kit::test]
fn scrolling_up_into_a_long_plan_moves_as_far_as_the_wheel_turns(cx: &mut TestAppContext) {
    let plan = just_over_4_kb(&"Each train waits at the signal until the block ahead is clear. ".repeat(6));
    let request = ApprovalRequest {
        about: About::Call("toolu-plan".into()),
        ..approval_request("approval-plan", asking_for(&plan))
    };
    let approved = decided("approval-plan", approve_plan());
    let planned = vec![
        typed_call("msg-plan", "toolu-plan", Call::Plan),
        request.into(),
        approved,
        said("toolu-plan", "User has approved your plan."),
    ];
    let (_fake, mut ui, _) = open_on_a_chat(
        cx,
        turns(vec![
            ("say:a short reply first".to_string(), vec![text("msg-1", "a short reply first")]),
            ("Plan the change first.".to_string(), planned),
            ("reply".to_string(), vec![text("msg-2", &taller_than_the_window())]),
        ]),
    );
    let transcript = ui.transcript().unwrap();
    let at_the_top = ui.cx.read_entity(&transcript, |t, _| t.event_at(t.list().top().row));
    let reply = |event: SessionEvent| matches!(event.body, EventBody::Assistant { message_id: Some(id), .. } if id == "msg-2".into());
    assert!(at_the_top.is_some_and(reply), "the reply fills the window, so the plan starts out of sight");

    let steps = steps_up_to_the_start(&mut ui, &transcript);

    each_went_as_far_as_the_wheel(&steps);
    let kept = ui.cx.read_entity(&transcript, |t, _| t.kept_texts());
    assert!(kept.contains(&plan), "the plan, drawn in its card, was parsed as the wheel passed it");
}

/// The window comes to the text before its row has been drawn, as when a fling or a drag of the scrollbar takes it
/// there.
#[gpui_kit::test]
fn a_long_text_parsed_once_it_is_at_the_top_of_the_window_moves_nothing_on_screen(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_on_a_chat(cx, a_long_thought_then(&taller_than_the_window()));
    let transcript = ui.transcript().unwrap();
    let thought = thought_row(&ui, &transcript);
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());

    // With nothing else let run, so the thought's parse is still under way when it comes to the top of the window.
    while top(&ui).row > thought {
        let up = ScrollDelta::Pixels(point(px(0.0), px(10.0)));
        ui.cx.update_window(ui.handle, |_, window, cx| window.scroll("transcript", up, cx)).unwrap();
    }
    assert_eq!(top(&ui).row, thought, "the thought is at the top, as a line");
    assert!(!ui.cx.read_entity(&transcript, |t, _| t.long_texts_parsed()), "and not parsed yet");
    let before = to_the_end(&ui, &transcript);
    ui.settle(A_FRAME);

    let after = to_the_end(&ui, &transcript);
    assert!((after - before).abs() < px(0.5), "what's on screen moved {:?} as the thought was parsed", after - before);
}

/// The thought opens under its line, rather than growing up past the window's top and taking the line with it.
#[gpui_kit::test]
fn a_long_thought_opened_from_its_line_at_the_top_of_the_window_opens_under_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_on_a_chat(cx, a_long_thought_then(&taller_than_the_window()));
    let transcript = ui.transcript().unwrap();
    let thought = thought_row(&ui, &transcript);
    while ui.cx.read_entity(&transcript, |t, _| t.list().top().row) > thought {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), STEP)));
        ui.settle(A_FRAME);
    }
    let above = |ui: &mut Ui<'_>| window_top(ui) - line(ui).bounds().top();
    let turn = above(&mut ui) - CUT;
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), turn)));
    ui.settle(A_FRAME);
    assert!((above(&mut ui) - CUT).abs() < px(0.5), "the line is cut off at the window's top");
    let before = line(&mut ui).bounds().top();

    let id = line(&mut ui).path().last().unwrap().clone();
    let at = point(px(20.0), CUT + px(4.0));
    ui.cx.update_window(ui.handle, |_, window, cx| window.click_at(id, at, cx)).unwrap();
    ui.settle(A_FRAME);

    assert_eq!(line(&mut ui).expanded(), Some(true), "the thought is open");
    assert!(ui.cx.read_entity(&transcript, |t, _| t.long_texts_parsed()), "and parsed");
    let moved = line(&mut ui).bounds().top() - before;
    assert!(moved.abs() < px(0.5), "the line moved {moved:?} as the thought opened under it");
}

/// The thought is long enough to be parsed on another thread.
fn a_long_thought_then(reply: &str) -> Vec<EventBody> {
    let thinking = just_over_4_kb(&"the signal box keeps a ledger of every train that passes. ".repeat(6));
    turns(vec![
        ("say:a short reply first".to_string(), vec![text("msg-1", "a short reply first")]),
        ("ponder:12:1".to_string(), vec![thought("msg-2", &thinking), text("msg-3", reply)]),
    ])
}

/// What's above it starts out of sight, and the way up to it is no longer than that.
fn taller_than_the_window() -> String {
    vec!["The lever frame holds each route clear until the train has gone by. ".repeat(4); 8].join("\n\n")
}

fn settle_at(ui: &mut Ui<'_>, newest: &SessionEvent) {
    let last = ui.row_of(newest);
    wait_for_the_list_to_settle(ui, last);
}

const CUT: Pixels = px(8.0);

fn line(ui: &mut Ui<'_>) -> ElementSnapshot {
    let mut lines = ui.labelled("Thinking");
    assert_eq!(lines.len(), 1, "one thought's line");
    lines.remove(0)
}

fn window_top(ui: &mut Ui<'_>) -> Pixels {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds().top()).unwrap()
}

fn thought_row(ui: &Ui<'_>, transcript: &Entity<Transcript>) -> usize {
    ui.cx.read_entity(transcript, |t, _| {
        (0..t.row_count()).find(|row| t.event_at(*row).is_some_and(|event| thinks(&event.body))).unwrap()
    })
}

fn thinks(body: &EventBody) -> bool {
    let EventBody::Assistant { blocks, .. } = body else { return false };
    blocks.iter().any(|block| matches!(block, ContentBlock::Thinking { .. }))
}

/// How far it is from the top of the window to the end of the list, by the rows' heights as measured.
fn to_the_end(ui: &Ui<'_>, transcript: &Entity<Transcript>) -> Pixels {
    ui.cx.read_entity(transcript, |t, _| {
        let (list, top) = (t.list(), t.list().top());
        let below: Pixels = (top.row..list.row_count()).map(|row| list.row_height(row).unwrap_or_default()).sum();
        below - top.offset
    })
}

/// Lets the list come to rest after each. Returns how far it was from the top of the window to the end of the session
/// after each.
fn steps_up_to_the_start(ui: &mut Ui<'_>, transcript: &Entity<Transcript>) -> Vec<Pixels> {
    let top = |ui: &Ui<'_>| ui.cx.read_entity(transcript, |t, _| t.list().top());
    let mut steps = vec![to_the_end(ui, transcript)];
    while top(ui) != Place::default() {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), STEP)));
        ui.settle(A_FRAME);
        steps.push(to_the_end(ui, transcript));
        assert!(steps.len() < 2000, "the top is never reached");
    }
    steps
}

/// Each step went as far as the wheel, but the last, which stops at the start however far that is.
fn each_went_as_far_as_the_wheel(steps: &[Pixels]) {
    let moved: Vec<Pixels> = steps.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let (last, before) = moved.split_last().unwrap();
    assert!(*last <= STEP + px(0.5), "the last step went {last:?}");
    let off = before.iter().enumerate().find(|(_, moved)| (**moved - STEP).abs() > px(0.5));
    assert!(off.is_none(), "step {off:?} of {} went another way than the wheel's {STEP:?}", before.len());
}
