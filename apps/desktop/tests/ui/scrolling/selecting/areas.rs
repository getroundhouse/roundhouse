use std::time::Duration;

use client_transcript::Transcript;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollDelta, ScrollEvent, SharedString, TestAppContext, point, px,
};
use protocol::event::EventBody;
use test_hub::TestHub;
use test_hub::events::text;

use super::super::{A_FRAME, press, turns};
use super::kinds::{ADVISOR_LINE, REPORT, settled_at_its_last_row};
use super::made_up::{advice, command, compacted, open_on_chats_of, show, subagent};
use super::{COMMAND_LINE, LAST, bounds, click, copy, head, on_the_reply_saying, tail};
use crate::support::Ui;

/// What the summary says to keep, in words the reply doesn't have.
const KEPT: &str = "timetables sidings junctions ";
/// The end of the summary, in words the reply doesn't have either, which starts out of sight.
const AFTER: &str = "Junctions, sidings, timetables.";
const FIRST: &str = "What was asked";
/// Longer than a wheel's turns take to count as one gesture, so the next turn goes to what it's over.
const A_PAUSE: Duration = Duration::from_secs(1);

/// The subagent tab's is in `super::tab`, since it opens a tab.
#[gpui_kit::test]
fn a_drag_held_past_each_long_text_in_a_row_s_area_scrolls_the_area_on(cx: &mut TestAppContext) {
    // What a subagent was asked, rather than the prompt that started it, is known by its call's place in the chat.
    let asked = long(1);
    // Only as many lines as take each past its area by twice what `held_past` asks, since the drag goes through them.
    let script = Vec::from_fn(20, |n| format!("echo signal {}", n + 1)).join("\n");
    let lines = |count: usize, line: &str| Vec::from_fn(count, |n| format!("{line}{}\n", n + 1)).concat();
    let areas = [
        ("long advice", advice(1, &long(1)), ADVISOR_LINE, "advice/"),
        (
            "a long ask of a subagent",
            subagent(1, &asked, &format!("{asked}."), REPORT),
            asked.as_str(),
            "prompt/event/",
        ),
        ("a long command", command(1, &script, &lines(20, "signal ")), COMMAND_LINE, "command/"),
        ("long output", command(1, "seq 1 18", &lines(18, "")), COMMAND_LINE, "output/"),
    ];
    let chat = |did: &Vec<EventBody>| {
        let mut did = did.clone();
        did.push(text("msg-last", LAST));
        turns(vec![("Look over the signals.".to_owned(), did)])
    };
    let (_fake, mut ui, chats, _) = open_on_chats_of(cx, Vec::from_iter(areas.iter().map(|(_, did, ..)| chat(did))));

    for ((name, _, line, part), chat) in areas.into_iter().zip(&chats) {
        show(&mut ui, chat);
        let lines = ui.labelled(line);
        let newest = lines.last().unwrap_or_else(|| panic!("{name}: no line labelled {line}"));
        ui.click(newest.path().last().unwrap().clone());
        ui.keep_to_the_end();
        settled_at_its_last_row(&mut ui);

        let transcript = ui.transcript().unwrap();
        held_past(&mut ui, &transcript, name, part);
    }
}

/// `times` as many words as the fewest that are, since a drag that holds on takes longer the further it has to go.
pub(super) fn long(times: usize) -> String {
    format!("{}Junctions last", "Timetables, sidings and points. ".repeat(50 * times))
}

/// The area should follow the drag to the text's end. `name` says which text it is if it doesn't.
pub(super) fn held_past(ui: &mut Ui<'_>, transcript: &Entity<Transcript>, name: &str, part: &str) {
    let text = drawn(ui, name, part);
    let area_id = ElementId::from((ElementId::from((text.clone(), "scroll")), "area"));
    let area = bounds(ui, area_id.clone());
    let before = bounds(ui, text.clone());
    let start = point(area.left() + px(60.0), area.top() + px(20.0));
    let below = point(start.x, area.bottom() + px(30.0));

    let (button, held) = (MouseButton::Left, Some(MouseButton::Left));
    press(ui, MouseDownEvent { button, position: start, click_count: 1, ..Default::default() });
    press(ui, MouseMoveEvent { position: below, pressed_button: held, ..Default::default() });
    ui.settle(A_FRAME);
    let pane = ui.pane();
    let after = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            if let Some(drawn) = window.try_find(text.clone()) {
                return drawn.bounds();
            }
            let pane = pane.as_ref().map(|pane| pane.read(cx));
            let showing = pane.map(WorkspacePane::showing);
            let subagent = pane.and_then(WorkspacePane::subagent_tab);
            let list = transcript.read(cx).list();
            let (top, scrolled) = (list.top(), list.scrolled());
            let area_after = window.try_find(area_id).map(|drawn| drawn.bounds());
            panic!(
                "{name} ({text:?}) missing after the held drag at {below:?}. Tab showing {showing:?}, \
                 subagent tab holds {subagent:?}. Transcript at {top:?}, {scrolled:?} down. \
                 Scroll area before {area:?}, after {area_after:?}"
            );
        })
        .unwrap();
    press(ui, MouseUpEvent { button, position: below, click_count: 1, ..Default::default() });

    assert!(before.bottom() > area.bottom() + px(100.0), "{name} starts far past its area: {before:?} in {area:?}");
    assert!((after.bottom() - area.bottom()).abs() < px(2.0), "{name} ends at its end: {after:?} in {area:?}");
}

/// Read from a frame without waiting, it can be missing, as when what came from the hub since moves it. A wait that
/// times out says what the window shows, so whether `name` had come at all.
pub(super) fn drawn(ui: &mut Ui<'_>, name: &str, part: &str) -> ElementId {
    let mut drawn = None;
    ui.wait(&format!("{name}, drawn"), |ui| {
        drawn = ui.shown(part).pop();
        drawn.is_some()
    });
    drawn.unwrap()
}

/// What the area has moved out of sight can't be pressed on.
#[gpui_kit::test]
fn a_press_below_a_long_summary_is_on_what_s_drawn_there(cx: &mut TestAppContext) {
    let (_fake, mut ui, summary) = with_a_long_summary(cx);

    // Indented less than the summary's list, so under its text.
    let on_it = on_the_reply_saying(&ui, summary.window, LAST);
    click(&mut ui, point(on_it.x + px(100.0), on_it.y), 2);
    let word = copy(&mut ui);

    assert!(!word.trim().is_empty() && LAST.contains(&word), "a word of the reply: {word:?}");
}

#[gpui_kit::test]
fn a_drag_held_past_a_long_summary_scrolls_it_on_either_way(cx: &mut TestAppContext) {
    let (_fake, mut ui, summary) = with_a_long_summary(cx);
    let area = bounds(&mut ui, summary.area);
    let start = point(area.left() + px(60.0), area.top() + px(40.0));
    let (below, above) = (point(start.x, area.bottom() + px(30.0)), point(start.x, area.top() - px(30.0)));
    let inside = point(start.x, area.bottom() - px(10.0));

    let (button, held) = (MouseButton::Left, Some(MouseButton::Left));
    press(&mut ui, MouseDownEvent { button, position: start, click_count: 1, ..Default::default() });
    press(&mut ui, MouseMoveEvent { position: inside, pressed_button: held, ..Default::default() });
    ui.settle(A_FRAME);
    let in_sight = copy(&mut ui);
    press(&mut ui, MouseMoveEvent { position: below, pressed_button: held, ..Default::default() });
    ui.settle(A_FRAME);
    let down = copy(&mut ui);
    press(&mut ui, MouseMoveEvent { position: above, pressed_button: held, ..Default::default() });
    ui.settle(A_FRAME);
    let up = copy(&mut ui);
    press(&mut ui, MouseUpEvent { button, position: above, click_count: 1, ..Default::default() });

    assert!(!in_sight.is_empty() && !in_sight.contains(AFTER), "its end starts out of sight: {:?}", tail(&in_sight));
    assert!(down.ends_with(AFTER), "down to the end of the summary: {:?}", tail(&down));
    assert!(up.starts_with(FIRST), "and up to its start: {:?}", head(&up));
}

#[gpui_kit::test]
fn a_drag_up_to_a_scrolled_summary_starts_at_what_shows_of_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, summary) = with_a_long_summary(cx);
    // So the end of the prompt above the compaction is in sight too.
    let size = ui.cx.update_window(ui.handle, |_, window, _| window.bounds().size).unwrap();
    ui.cx.simulate_window_resize(ui.handle, gpui_kit::size(size.width, size.height + px(300.0)));
    let window = settled_at_its_last_row(&mut ui);
    let area = bounds(&mut ui, summary.area.clone());
    assert!(area.top() > window.top() + px(150.0), "with room above the summary: {area:?} in {window:?}");
    turn_at(&mut ui, area.center(), px(-300.0));
    let area = bounds(&mut ui, summary.area);
    let from = on_the_reply_saying(&ui, window, LAST);
    let above = point(area.left() + px(60.0), area.top() - px(4.0));

    let (button, held) = (MouseButton::Left, Some(MouseButton::Left));
    press(&mut ui, MouseDownEvent { button, position: from, click_count: 1, ..Default::default() });
    press(&mut ui, MouseMoveEvent { position: above, pressed_button: held, ..Default::default() });
    press(&mut ui, MouseUpEvent { button, position: above, click_count: 1, ..Default::default() });
    let selected = copy(&mut ui);

    let words = KEPT.split_whitespace();
    assert!(words.clone().any(|word| selected.starts_with(word)), "from the list's words: {:?}", head(&selected));
}

struct Summary {
    window: Bounds<Pixels>,
    area: ElementId,
}

/// Opens on a chat with a long compaction summary, as the hub records the compaction the fake agent makes. The hub
/// goes with the test, so it's returned to be kept.
fn with_a_long_summary(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Summary) {
    // About twice as tall as its area, so its end is out of sight below it, and no taller, since a drag held past it
    // goes through all of it, twice.
    let keep = format!("{}\n\n{AFTER}", KEPT.repeat(50));
    let summary = format!("1. {FIRST}: the prompts so far.\n2. What to keep: {keep}");
    let chat = turns(vec![
        ("say:Hello".to_owned(), vec![text("msg-hello", "Hello")]),
        ("/compact the timetables, the sidings and the junctions".to_owned(), vec![compacted(&summary)]),
        (format!("say:{LAST}"), vec![text("msg-last", LAST)]),
    ]);
    let (hub, mut ui, _, _) = open_on_chats_of(cx, vec![chat]);
    let compacted = ui.events().into_iter().find(|event| matches!(event.body, EventBody::AgentCompacted { .. }));
    let seq = compacted.unwrap().seq;
    ui.click(SharedString::from(format!("compaction/event/{seq}/0")));
    ui.keep_to_the_end();
    let window = settled_at_its_last_row(&mut ui);
    let area = ElementId::from(SharedString::from(format!("summary-scroll/event/{seq}/0")));
    (hub, ui, Summary { window, area: ElementId::from((area, "area")) })
}

/// Down the page when `y` is less than nothing, as a new gesture.
fn turn_at(ui: &mut Ui<'_>, at: Point<Pixels>, y: Pixels) {
    ui.cx.executor().advance_clock(A_PAUSE);
    press(ui, MouseMoveEvent { position: at, ..Default::default() });
    press(ui, ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(0.0), y)), ..Default::default() });
    ui.settle(A_FRAME);
}
