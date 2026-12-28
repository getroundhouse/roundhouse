#![cfg(test)]

use std::time::Duration;

use client_transcript::{Place, Transcript};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollDelta,
    TestAppContext, point, px,
};
use protocol::event::{AgentRunState, ContentBlock, EventBody, SessionEvent};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{finished_turn, text, turn_ending_with, user_prompt};

use super::{LONG, just_over_4_kb, open_on_a_chat, open_on_a_chat_saying, open_on_a_long_chat, prose, turns};
use crate::support::Ui;

/// A frame's time, for letting the list measure what it does a few rows to a frame.
pub(super) const A_FRAME: Duration = Duration::from_millis(16);

#[gpui_kit::test]
fn a_run_of_hidden_updates_does_not_leave_the_latest_screen_empty(cx: &mut TestAppContext) {
    let mut events = vec![text("first", "The signal is clear.")];
    events.extend((0..650).map(|_| EventBody::AgentState { state: AgentRunState::Idle }));
    let (_hub, mut ui, state) = open_on_a_chat(cx, events);
    assert!(ui.texts_shown().contains("The signal is clear."));
    let transcript = ui.transcript().unwrap();
    assert_eq!(ui.cx.read_entity(&transcript, |t, _| t.log().loaded_items().len()), 1);
    ui.cx.update_entity(&transcript, Transcript::toggle_diagnostics);
    ui.wait("the recorded status for diagnostics", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.log().item_of(state.seq).is_some())
    });
    ui.cx.update_entity(&transcript, Transcript::toggle_diagnostics);
    ui.wait("the earlier reply again", |ui| ui.texts_shown().contains("The signal is clear."));
}

#[gpui_kit::test]
fn a_message_split_across_the_first_window_can_be_read_to_its_start(cx: &mut TestAppContext) {
    let mut reply = text("one", "First signal");
    let EventBody::Assistant { blocks, .. } = &mut reply else { unreachable!() };
    blocks.extend((1..650).map(|i| ContentBlock::text(format!("Signal {i}"))));
    let (_hub, mut ui, _) = open_on_a_chat(cx, vec![reply]);
    assert!(ui.texts_shown().contains("Signal 649"));
    let transcript = ui.transcript().unwrap();
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(0);
        cx.notify();
    });
    wait_for_the_list_to_settle(&mut ui, 0);
    assert!(ui.texts_shown().contains("First signal"));
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_latest();
        cx.notify();
    });
    wait_for_the_list_to_settle(&mut ui, 0);
    assert!(ui.texts_shown().contains("Signal 649"));
}

/// Pages of history come from where the hub's store keeps them, a page at a time as scrolled to.
#[gpui_kit::test]
fn long_history_loads_a_page_at_a_time_as_it_is_scrolled_to(cx: &mut TestAppContext) {
    let (hub, newest) = long_session();

    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    let transcript = ui.transcript().unwrap();
    let total = wait_for_the_tail(&mut ui, &newest);
    assert!(total > 700);
    let loaded = ui.cx.read_entity(&transcript, |t, _| t.loaded_events());
    assert!(loaded < total, "{loaded} of {total}");
    assert!(ui.cx.read_entity(&transcript, |t, _| !t.log().covers(0)));

    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(0);
        cx.notify();
    });
    ui.wait("the first page to load", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.window_ready() && t.log().covers(0) && !t.log().covers(total - 1))
    });
    assert!(matches!(
        ui.cx.read_entity(&transcript, |t, _| t.log().item_of(Seq::FIRST).unwrap().body.clone()),
        protocol::client::reader::Body::UserPrompt { .. }
    ));
}

#[gpui_kit::test]
fn the_scrollbar_s_thumb_goes_up_a_long_session_as_steadily_as_the_wheel_does(cx: &mut TestAppContext) {
    // Rows of unlike lengths in no order, since rows alike hide what an estimate gets wrong, and enough that an older
    // page arrives on the way up.
    let (_fake, mut ui) = open_on_a_chat_saying(cx, 450, |i| match i {
        _ if i % 100 == 50 => {
            just_over_4_kb(&format!("Train {i} keeps to the main line through the junction. ").repeat(6))
        }
        _ if i % 5 == 0 => vec![format!("Train {i} waits for the block ahead. "); [1, 2, 1, 3][i / 5 % 4]].join("\n\n"),
        _ => "train {i} is on the main line. ".repeat([1, 2, 1, 1, 1][i * 3 % 5]),
    });
    let transcript = ui.transcript().unwrap();
    ui.frame();
    assert!((thumb(&ui) - 1.0).abs() < f32::EPSILON, "it starts at the end, not at {}", thumb(&ui));

    let read = |ui: &Ui<'_>| {
        ui.cx.read_entity(&transcript, |t, _| {
            let (thumb, tall) = t.list().thumb();
            Step { thumb, tall, in_the_log: t.loaded_rows(), in_the_list: t.list().loaded_rows() }
        })
    };
    let mut steps = vec![read(&ui)];
    let mut long = std::collections::HashSet::new();
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());
    // Under half as far as the window is tall, so every row still passes through it.
    let wheel = px(300.0);
    while top(&ui) != Place::default() {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), wheel)));
        let row = top(&ui).row;
        wait_for_the_list_to_settle(&mut ui, row);
        steps.push(read(&ui));
        ui.cx.read_entity(&transcript, |t, _| {
            long.extend(t.kept_texts().into_iter().filter(|text| text.len() > 4 * 1024));
        });
        assert!(steps.len() < 5000, "the top is never reached");
    }

    assert!(ui.cx.read_entity(&transcript, |t, _| t.log().covers(0) && !t.log().earlier()));
    assert_eq!(long.len(), 4, "the long replies, parsed on another thread");

    // So the list passed through every row and jumped over none.
    let (travelled, tall) = (wheel * (steps.len() - 1), steps[steps.len() - 1].tall);
    assert!(travelled > tall * 0.95 && travelled < tall * 1.05, "{travelled:?} of wheel through {tall:?}");
    assert!(thumb(&ui).abs() < f32::EPSILON, "it ends at the top, not at {}", thumb(&ui));
    let steady = went_up_steadily(&steps);
    assert!(steady > steps.len() / 2, "only {steady} of {} steps had no page arriving to excuse them", steps.len());

    goes_back_down_steadily(&mut ui, wheel * 3.0);
}

fn goes_back_down_steadily(ui: &mut Ui<'_>, turn: Pixels) {
    let mut down = vec![thumb(ui)];
    while thumb(ui) < 1.0 {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), -turn)));
        down.push(thumb(ui));
        assert!(down.len() < 5000, "the end is never reached");
    }
    let mut moved: Vec<f32> = down.windows(2).map(|pair| pair[1] - pair[0]).collect();
    moved.pop();
    let (least, most) = moved.iter().fold((f32::MAX, 0f32), |(least, most), step| (least.min(*step), most.max(*step)));
    assert!(most - least < most * 0.01, "steps from {least} to {most}");
}

struct Step {
    /// From 0 to 1.
    pub(super) thumb: f32,
    pub(super) tall: Pixels,
    /// How many rows the log has, with the row that shows what's streaming.
    pub(super) in_the_log: usize,
    /// A page goes into the log on another thread, and the list is told of it as the transcript catches up.
    pub(super) in_the_list: usize,
}

impl Step {
    pub(super) fn is_loading(&self) -> bool {
        self.in_the_log != self.in_the_list
    }
}

/// The session's height stays as it is but while an older page arrives and takes the place of the guess at it. Returns
/// how many steps were held to that, with no page arriving.
fn went_up_steadily(steps: &[Step]) -> usize {
    let (mut usual, mut steady): (Option<f32>, usize) = (None, 0);
    for (step, pair) in steps[..steps.len() - 1].windows(2).enumerate() {
        let (before, after) = (&pair[0], &pair[1]);
        let paged = before.in_the_list != after.in_the_list || before.is_loading() || after.is_loading();
        assert!(
            before.tall == after.tall || paged,
            "the session's height went from {:?} to {:?} with no page arriving",
            before.tall,
            after.tall
        );
        if paged || before.tall != after.tall {
            usual = None;
            continue;
        }
        let distance = before.thumb - after.thumb;
        let usual = *usual.get_or_insert(distance);
        assert!(
            (distance - usual).abs() < usual * 0.01,
            "step {step} went {distance} where those before it went {usual}"
        );
        steady += 1;
    }
    steady
}

#[gpui_kit::test]
fn dragging_the_scrollbar_s_thumb_stops_part_way_through_a_long_reply(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_few_very_long_rows(cx);
    let transcript = ui.transcript().unwrap();
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(20.0))));
    let bar = ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap();
    let thumb_at = point(bar.right() - px(8.0), bar.bottom() - px(30.0));
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());
    let before = top(&ui);

    ui.drag(thumb_at, point(thumb_at.x, thumb_at.y - px(40.0)));

    let after = top(&ui);
    assert_eq!(after.row, before.row, "a short drag stays in the same reply");
    assert!(after.offset > px(0.0) && after.offset < before.offset, "{before:?} to {after:?}");
}

#[gpui_kit::test]
fn the_scrollbar_s_thumb_keeps_its_length_through_a_few_very_long_rows(cx: &mut TestAppContext) {
    // The long rows' lengths have to be gone by, since whichever is drawn first says little about the rest.
    let (_fake, mut ui) = open_on_a_few_very_long_rows(cx);
    let transcript = ui.transcript().unwrap();
    ui.frame();
    let height = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().thumb().1);
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());

    let mut heights = vec![height(&ui)];
    while top(&ui) != Place::default() {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
        heights.push(height(&ui));
        assert!(heights.len() < 2000, "the top is never reached");
    }

    let lurch = heights.windows(2).map(|pair| ((pair[1] - pair[0]) / pair[0]).abs()).fold(0.0, f32::max);
    assert!(lurch < 0.05, "the session's height changed by {lurch} in a step");
    let (least, most) = heights.iter().fold((heights[0], heights[0]), |(least, most), h| (least.min(*h), most.max(*h)));
    assert!(most < least * 1.25, "the session's height went from {least:?} to {most:?}");
}

#[gpui_kit::test]
fn dragging_the_scrollbar_s_thumb_goes_through_the_session_only_the_way_the_thumb_goes(cx: &mut TestAppContext) {
    // Each is as long as rows of heights far apart need, and no longer, since every row that loads is laid out.
    let (_fake, mut ui) = open_on_a_chat_saying(cx, 450, |i| prose([1, 2, 4, 1, 2, 10][i % 6], i));
    let transcript = ui.transcript().unwrap();
    let total = ui.cx.read_entity(&transcript, |t, _| t.row_count());
    assert!(ui.cx.read_entity(&transcript, |t, _| !t.log().covers(0)), "the start isn't loaded yet");
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(20.0))));
    let bar = ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap();
    let mut at = point(bar.right() - px(8.0), bar.bottom() - px(30.0));
    let top = |ui: &Ui<'_>| {
        let top = ui.cx.read_entity(&transcript, |t, _| t.list().top());
        (top.row, top.offset)
    };
    press(&mut ui, MouseDownEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() });

    let mut tops = vec![top(&ui)];
    let mut half_way = None;
    while at.y > bar.top() + px(30.0) {
        at.y -= px(4.0);
        let held = Some(MouseButton::Left);
        press(&mut ui, MouseMoveEvent { position: at, pressed_button: held, ..Default::default() });
        if half_way.is_none() && at.y < bar.center().y {
            half_way = Some((thumb(&ui), top(&ui).0));
            let row = top(&ui).0;
            ui.play(A_FRAME);
            ui.wait_saying(
                "the rows there to load",
                |ui| ui.cx.read_entity(&transcript, |t, _| t.log().covers(row)),
                |ui| {
                    ui.cx.read_entity(&transcript, |t, _| format!("row={row} top={:?} {}", t.list().top(), t.loading()))
                },
            );
        }
        tops.push(top(&ui));
    }
    press(&mut ui, MouseUpEvent { button: MouseButton::Left, position: at, click_count: 1, ..Default::default() });

    let (fraction, row) = half_way.unwrap();
    assert!((0.4..0.6).contains(&fraction), "half way up the track, the thumb is at {fraction}");
    assert!((total * 2 / 5..total * 3 / 5).contains(&row), "and row {row} of {total} is at the top");
    // An older page that arrives can move what's under the thumb a little either way. Otherwise the transcript only
    // goes up.
    let back: Vec<_> = tops.windows(2).filter(|pair| pair[1] > pair[0]).collect();
    assert!(back.len() <= total / 250 + 1, "the transcript went back down {back:?}");
    assert!(
        tops[tops.len() - 1].0 < total / 10,
        "and the thumb near the top shows the start: {:?}",
        tops[tops.len() - 1]
    );
}

/// Returns how many rows the chat has, as its log says.
#[track_caller]
pub(super) fn wait_for_the_tail(ui: &mut Ui<'_>, newest: &SessionEvent) -> usize {
    let (transcript, last) = (ui.transcript().unwrap(), ui.row_of(newest));
    let loaded = |ui: &mut Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.drawn_event_at(last).is_some());
    let loading =
        |ui: &mut Ui<'_>| format!("row {last} isn't loaded: {}", ui.cx.read_entity(&transcript, |t, _| t.loading()));
    ui.wait_saying("the tail to load", loaded, loading);
    last + 1
}

/// Nothing is drawn after that, since that could bring another page.
#[track_caller]
pub(super) fn wait_for_the_list_to_settle(ui: &mut Ui<'_>, row: usize) {
    let transcript = ui.transcript().unwrap();
    let drawn = |ui: &mut Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.log().covers(row));
    let loading =
        |ui: &mut Ui<'_>| format!("waiting for row {row}: {}", ui.cx.read_entity(&transcript, |t, _| t.loading()));
    ui.wait_saying("the rows there to load", drawn, loading);
    ui.wait_for_the_chat_to_settle();
}

/// Rows load under the thumb and turn out other heights than they were taken to be, which mustn't move the page under
/// a pointer that holds still.
#[gpui_kit::test]
fn a_place_on_the_scrollbars_track_is_the_same_row_however_long_the_thumb_rests_there(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    let transcript = ui.transcript().unwrap();
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(20.0))));
    let bar = ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap();
    let from = point(bar.right() - px(8.0), bar.bottom() - px(30.0));
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top().row);
    let tall = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().thumb().1);
    let held = Some(MouseButton::Left);
    let before = tall(&ui);
    press(&mut ui, MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() });

    // Into rows that haven't been fetched. The row is read before anything else runs, since after a frame the list
    // keeps what's on screen still.
    let rest = point(from.x, bar.center().y);
    let moved = MouseMoveEvent { position: rest, pressed_button: held, ..Default::default() };
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(moved.to_platform_input(), cx)).unwrap();
    let row = top(&ui);
    // The scrollbar draws a drag no more often than the display does.
    ui.play(A_FRAME);
    ui.wait("the rows there to load", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.log().covers(row) && t.list().loaded_rows() == t.loaded_rows())
    });

    // As a hand resting on it does, while the rows that loaded are measured a few to a frame.
    let mut tops = vec![top(&ui)];
    for _ in 0..40 {
        press(&mut ui, MouseMoveEvent { position: rest, pressed_button: held, ..Default::default() });
        ui.play(A_FRAME);
        tops.push(top(&ui));
    }

    assert_ne!(tall(&ui), before, "the rows that loaded aren't as tall as they were taken to be");
    assert!(tops.iter().all(|top| top.abs_diff(row) <= 1), "the page moved under a thumb held still: {tops:?}");
}

pub(super) fn press(ui: &mut Ui<'_>, event: impl gpui_kit::InputEvent) {
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(event.to_platform_input(), cx)).unwrap();
    ui.frame();
}

pub(super) fn thumb(ui: &Ui<'_>) -> f32 {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().thumb().0)
}

/// A prompt screens long and three replies as long, open at its end. The hub goes with the test, so it's returned to
/// be kept.
fn open_on_a_few_very_long_rows(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    // A few windows tall each, which is all a row whose length is gone by needs, and no taller, since the wheel goes
    // through all of them.
    let reply = vec!["the signal box keeps a ledger. ".repeat(40); 8].join("\n\n");
    let script = vec![format!("whole:{reply}"); 3].join("; ");
    let said = Vec::from_fn(3, |i| text(&format!("msg-{i}"), &reply));
    let (hub, ui, _) = open_on_a_chat(cx, turns(vec![(script, said)]));
    (hub, ui)
}

fn long_session() -> (TestHub, SessionEvent) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    for said in Vec::from_iter(0..LONG).chunks(25) {
        let said = said.iter().map(|&i| text(&format!("msg-{i}"), &format!("message {i}")));
        turn_ending_with(&mut events, user_prompt("Keep the ledger."), said, finished_turn(12, 0.04));
    }
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let newest = hub.events_from(&chat, Seq::default()).pop().unwrap();
    (hub, newest)
}
