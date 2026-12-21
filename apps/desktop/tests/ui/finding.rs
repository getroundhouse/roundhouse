//! The app decides what the bar shows of a chat, so each window opens on a fake hub holding a made-up chat.

#![cfg(test)]

use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::capability::calls::call::Runs;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId, SessionStatus, SettledAt};
use test_hub::TestHub;
use test_hub::events::{
    command, launched, printed, subagent, subagent_ended, subagent_started, text, turn, user_prompt, within,
};

use crate::support::{Ui, open_on_the_chat};

/// Longer than the bar waits for typing to pause.
const PAUSE: Duration = Duration::from_secs(1);
pub(crate) const FRAME: Duration = Duration::from_millis(16);
const COMMAND_LINE: &str = "Run";
const SUBAGENT_LINE: &str = "Look around";

fn says(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.find_says())
}

fn found_row(ui: &Ui<'_>) -> Option<usize> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row())
}

fn command_open(ui: &mut Ui<'_>) -> Option<bool> {
    ui.labelled(COMMAND_LINE).first().and_then(ElementSnapshot::expanded)
}

fn messages(events: &mut Vec<EventBody>, count: usize) {
    turn(events, user_prompt("Count."), Vec::from_fn(count, |i| text(&format!("count-{i}"), &format!("message {i}"))));
}

fn chat_of(events: Vec<EventBody>, loaded: usize) -> (TestHub, SessionId, Vec<SessionEvent>) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let held = hub.events_from(&chat, Seq::new(1)).into_iter().take(loaded).collect();
    (hub, chat, held)
}

/// Opens Find's bar and types `query`, then lets the pause the bar waits for go by.
pub(crate) fn find(ui: &mut Ui<'_>, query: &str) {
    ui.press("secondary-f");
    assert!(ui.has("find-bar"));
    ui.input(query);
    ui.cx.executor().advance_clock(PAUSE);
}

/// The transcript scrolls toward the match a step a frame, asking for each next frame itself until it's there, and
/// then for none.
#[track_caller]
pub(crate) fn settle_with_the_match_in_view(ui: &mut Ui<'_>) {
    let transcript = ui.transcript().unwrap();
    ui.settle(FRAME);
    assert_eq!(
        ui.cx.read_entity(&transcript, |t, _| t.match_in_view()),
        Some(true),
        "the frames the transcript asked for bring the match into view below the bar"
    );
}

#[gpui_kit::test]
fn cmd_f_finds_in_the_whole_chat_and_opens_what_a_match_is_in(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    turn(
        &mut events,
        user_prompt("Echo a needle."),
        [command("echo", "toolu-1", "echo a-needle-printed", None), printed("toolu-1", "a-needle-printed")],
    );
    // Far more events than the transcript loads to start with, so the call isn't among them.
    messages(&mut events, 700);
    turn(&mut events, user_prompt("Say the last needle."), [text("last", "the last needle")]);
    let (hub, chat, events) = chat_of(events, 50);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    let call = events.iter().find(|e| matches!(&e.body, EventBody::Assistant { .. })).unwrap();
    let call_row = ui.row_of(call);
    let took_the_first = |e: &&SessionEvent| SettledAt::of(e).is_some_and(|(p, _)| p == events[0].seq);
    let first_row = ui.row_of(events.iter().find(took_the_first).unwrap());
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(call_row).is_none()), "the call isn't loaded");

    find(&mut ui, "NEEDLE");

    // The first shown is the first on screen, at the end of the chat.
    ui.wait("every match to be counted", |ui| says(ui).as_deref() == Some("4 of 5"));
    ui.press("enter");
    assert_eq!(says(&ui).as_deref(), Some("5 of 5"));
    // Round to the second at once, so it's gone to before the page that holds it is asked for. Its row is sent to the
    // top, under the bar, and once it loads the list scrolls it down from under it.
    ui.press_at_once(&["enter", "enter"]);
    assert_eq!(says(&ui).as_deref(), Some("2 of 5"));
    assert_eq!(found_row(&ui), Some(call_row), "the command, in its call");
    ui.wait("the call to load", |ui| ui.cx.read_entity(&transcript, |t, _| t.event_at(call_row).is_some()));
    ui.wait("the call to open", |ui| command_open(ui) == Some(true));
    settle_with_the_match_in_view(&mut ui);

    ui.press("secondary-shift-g");
    assert_eq!(says(&ui).as_deref(), Some("1 of 5"), "and back");
    assert_eq!(found_row(&ui), Some(first_row), "to the first prompt");

    ui.press("escape");
    assert!(!ui.has("find-bar"), "Escape closes the bar");
    assert_eq!(says(&ui), None);
    assert_eq!(command_open(&mut ui), Some(true), "and what it opened stays open");
}

/// What's counted in the agent's words is what they show, and not a link's address. The match ends a reply taller than
/// the window, whose row is sent to the top, so it's below the window until the list scrolls to it.
#[gpui_kit::test]
fn a_match_in_a_reply_far_up_the_chat_is_brought_into_view_below_the_bar(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    // As few short paragraphs as put it past the window's bottom, since longer ones only cost time to lay out.
    let paragraphs =
        |reply: usize, parts: usize| Vec::from_fn(parts, |part| format!("Reply {reply}, part {part}.")).join("\n\n");
    let reply = format!("{}\n\nThe **needle** is in [this reply](https://example.com/needle), once", paragraphs(0, 40));
    turn(&mut events, user_prompt("Where's the needle?"), [text("found", &reply)]);
    turn(
        &mut events,
        user_prompt("Go on."),
        Vec::from_fn(10, |reply| text(&format!("on-{reply}"), &paragraphs(reply + 1, 5))),
    );
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();

    find(&mut ui, "needle");

    ui.wait("the matches to be counted", |ui| says(ui).as_deref() == Some("1 of 2"));
    ui.press("enter");
    assert_eq!(says(&ui).as_deref(), Some("2 of 2"));
    let row = found_row(&ui).unwrap();
    let in_a_reply = |ui: &Ui<'_>| {
        ui.cx.read_entity(&transcript, |t, _| {
            t.event_at(row).is_some_and(|event| matches!(event.body, EventBody::Assistant { .. }))
        })
    };
    ui.wait("the reply to load", |ui| ui.cx.read_entity(&transcript, |t, _| t.event_at(row).is_some()));
    assert!(in_a_reply(&ui), "the second is in the reply");
    settle_with_the_match_in_view(&mut ui);
}

/// Once everything is counted and drawn nothing else in the window asks for a frame, so the frames that scroll the
/// second match into view are only the ones the transcript asks for.
#[gpui_kit::test]
fn a_match_below_the_window_in_a_row_it_shows_is_brought_into_view_with_frames_it_asks_for(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    let between = Vec::from_fn(60, |part| format!("Part {part}.")).join("\n\n");
    turn(
        &mut events,
        user_prompt("Where are they?"),
        [text("found", &format!("A needle here.\n\n{between}\n\nA needle there."))],
    );
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    find(&mut ui, "needle");
    ui.wait("the matches to be counted", |ui| says(ui).as_deref() == Some("1 of 2"));
    settle_with_the_match_in_view(&mut ui);
    let row = found_row(&ui);

    ui.press("enter");

    assert_eq!(says(&ui).as_deref(), Some("2 of 2"));
    assert_eq!(found_row(&ui), row, "in the same reply");
    let in_view = ui.cx.read_entity(&transcript, |t, _| t.match_in_view());
    assert_eq!(in_view, Some(false), "drawn, at its end, below the window");
    settle_with_the_match_in_view(&mut ui);
}

/// The chat goes no further up, so a scroll toward it moves nothing.
#[gpui_kit::test]
fn a_match_the_chat_can_t_scroll_to_asks_for_no_more_frames_once_that_s_moved_nothing(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    turn(&mut events, user_prompt("Where's the needle?"), [text("found", "Nowhere else.")]);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    find(&mut ui, "needle");
    ui.wait("the match to be counted", |ui| says(ui).as_deref() == Some("1 of 1"));

    let frames = (0..200).take_while(|_| ui.play(FRAME) > 0).count();

    assert!(frames < 10, "it stops once the chat can go no further, not after {frames} frames");
}

/// Windows and Linux apps have these keys, besides Ctrl-G and Ctrl-Shift-G.
#[cfg(not(target_os = "macos"))]
#[gpui_kit::test]
fn off_the_mac_f3_and_shift_f3_step_through_the_matches_too(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    turn(&mut events, user_prompt("Say a needle."), [text("said", "a needle")]);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    find(&mut ui, "needle");
    ui.wait("the matches", |ui| says(ui).as_deref() == Some("1 of 2"));

    ui.press("f3");
    assert_eq!(says(&ui).as_deref(), Some("2 of 2"));
    ui.press("shift-f3");
    assert_eq!(says(&ui).as_deref(), Some("1 of 2"));
}

#[gpui_kit::test]
fn what_s_typed_is_found_as_it_s_typed_and_the_bar_says_when_nothing_is(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    turn(&mut events, user_prompt("Is the **parser** at work?"), [text("said", "Here is the **parser** at work")]);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    find(&mut ui, "parser at");
    // In the prompt, which is Markdown too, and in the reply, both across the bold.
    ui.wait("the matches", |ui| says(ui).as_deref() == Some("1 of 2"));

    ui.input("x");
    ui.cx.executor().advance_clock(PAUSE);
    ui.wait("no match", |ui| says(ui).as_deref() == Some("No matches"));
    assert!(ui.off("find-next"), "with nothing to go to");
}

#[gpui_kit::test]
fn one_letter_is_found_only_in_what_s_loaded_and_the_count_says_so(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    turn(
        &mut events,
        user_prompt("Where's the zebra crossing?"),
        [text("said", "the zebra crossing, which isn't loaded")],
    );
    messages(&mut events, 700);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(1).is_none()), "the first reply isn't loaded");

    find(&mut ui, "z");
    ui.wait("the bar to say so", |ui| says(ui).is_some_and(|says| says.contains("No matches")));
    assert_eq!(says(&ui).as_deref(), Some("No matches loaded"), "though the first prompt and reply have one");

    ui.input("e");
    ui.cx.executor().advance_clock(PAUSE);
    ui.wait("the hub to find them", |ui| says(ui).as_deref() == Some("1 of 2"));
}

#[gpui_kit::test]
fn a_match_in_what_a_subagent_was_asked_opens_its_call_and_is_drawn_with_its_marks(cx: &mut TestAppContext) {
    // Nothing else in the chat says "Look around." with the full stop, and it works in the background, so its call has
    // lines to open to.
    let asked = format!("{SUBAGENT_LINE}.");
    let mut events = Vec::new();
    turn(
        &mut events,
        user_prompt("Send a subagent."),
        [
            subagent("send", "toolu-1", "Explore", SUBAGENT_LINE, &asked, Runs::Background),
            subagent_started("toolu-1", "Explore", SUBAGENT_LINE, &asked),
            launched("toolu-1"),
            within("toolu-1", command("ls", "toolu-2", "ls", None)),
            within("toolu-1", printed("toolu-2", "README.md")),
            subagent_ended("toolu-1", "There's a README here.", 1_000),
            text("done", "done"),
        ],
    );
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    // The call's line comes after the transcript, on the chat's own follow.
    let line_open = |ui: &mut Ui| ui.labelled(SUBAGENT_LINE).first().and_then(ElementSnapshot::expanded);
    ui.wait("its call's line", |ui| line_open(ui).is_some());
    assert_eq!(line_open(&mut ui), Some(false));

    find(&mut ui, "around.");

    ui.wait("the match", |ui| says(ui).as_deref() == Some("1 of 1"));
    ui.wait("its call to open", |ui| {
        ui.labelled(SUBAGENT_LINE).first().and_then(ElementSnapshot::expanded) == Some(true)
    });
    ui.wait("the highlighted match", |ui| ui.cx.read_entity(&transcript, |t, _| t.match_in_view()) == Some(true));
}

#[gpui_kit::test]
fn the_wheel_over_the_bar_scrolls_the_chat(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    messages(&mut events, 100);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    find(&mut ui, "zebra");
    ui.wait("the bar to say so", |ui| says(ui).is_some_and(|says| says.contains("No matches")));
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().top());
    let before = top(&ui);

    ui.scroll("find-says", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    ui.settle(FRAME);

    assert_ne!(top(&ui), before, "it scrolled");
}

#[gpui_kit::test]
fn find_reaches_the_end_of_a_long_single_line_of_original_mcp_json(cx: &mut TestAppContext) {
    use protocol::capability::calls::CallOutput;
    use protocol::capability::calls::output::McpContent;
    use test_hub::events::{first_turn, mcp, typed_result};

    let data = serde_json::json!({"route": "Oslo–Bergen ".repeat(1800), "terminus": "Siding"});
    let content = vec![McpContent::Text { text: data.to_string() }];
    let output = CallOutput::Mcp { content, summary: None, structured: Some(data) };
    let call = mcp("msg", "route", "timetable", "get_route", serde_json::json!({}));
    let events = first_turn(user_prompt("Where does the route end?"), [call, typed_result("route", output, false)]);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click_labelled("Get route", 0);
    ui.click_labelled("Show original", 0);

    find(&mut ui, "Siding");

    ui.wait("the match at the end of the line", |ui| says(ui).as_deref() == Some("1 of 1"));
    settle_with_the_match_in_view(&mut ui);
    assert!(ui.visible("original/event/3/0"));
}

#[gpui_kit::test]
fn an_offscreen_failure_is_counted_once_at_the_last_attempt(cx: &mut TestAppContext) {
    let first = protocol::fixtures::request_failed("You've reached your limit.", None);
    let mut second = first.clone();
    let EventBody::RequestFailed { again, .. } = &mut second else { panic!() };
    *again = Some(protocol::event::Again { previous: Seq::FIRST, times: 2 });
    let mut events = vec![first, second];
    messages(&mut events, 700);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    find(&mut ui, "limit");
    ui.wait("the one failure", |ui| says(ui).as_deref() == Some("1 of 1"));
    assert_eq!(found_row(&ui), Some(1));
    ui.wait("the last attempt", |ui| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.event_at(1).is_some()));
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
}

#[gpui_kit::test]
fn a_miss_never_downloads_the_long_replies_outside_the_window(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    let words = "x".repeat(20 * 1024);
    turn(&mut events, user_prompt("Hello."), (0..6).map(|i| text(&format!("big{i}"), &words)));
    messages(&mut events, 700);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let before = hub.asked().count("Transcripts.read_part");
    find(&mut ui, "zebracorn");
    ui.wait("the whole chat", |ui| says(ui).as_deref() == Some("No matches"));
    assert!(hub.asked().count("Transcripts.find") > 0);
    assert_eq!(hub.asked().count("Transcripts.read_part"), before);
}

#[gpui_kit::test]
fn a_command_and_its_output_each_count_once_and_only_the_selected_passage_loads(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    let output = format!("{}parser{}", "x".repeat(65_534), "y".repeat(800_000));
    turn(&mut events, user_prompt("Run it."), [command("echo", "c", "echo parser", None), printed("c", &output)]);
    messages(&mut events, 700);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let before = hub.asked().count("Transcripts.read_part");
    find(&mut ui, "parser");
    ui.wait("the command", |ui| says(ui).as_deref() == Some("1 of 2") && command_open(ui) == Some(true));
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(hub.asked().count("Transcripts.read_part"), before);
    let row = found_row(&ui);
    ui.press("enter");
    ui.wait("its output passage", |ui| {
        hub.asked().count("Transcripts.read_part") > before && says(ui).as_deref() == Some("2 of 2")
    });
    ui.wait("the passage to load", |ui| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.window_ready()));
    assert_eq!(found_row(&ui), row);
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(hub.asked().count("Transcripts.read_part"), before + 1);
}

#[gpui_kit::test]
fn find_keeps_a_match_beyond_the_first_window_of_a_single_message(cx: &mut TestAppContext) {
    let mut reply = text("one", "First signal");
    let EventBody::Assistant { blocks, .. } = &mut reply else { panic!() };
    blocks.extend((1..650).map(|i| protocol::event::ContentBlock::text(format!("Signal {i}"))));
    let mut events = vec![reply];
    messages(&mut events, 700);
    let (hub, chat, _) = chat_of(events, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    find(&mut ui, "Signal 600");
    let transcript = ui.transcript().unwrap();
    ui.wait("the late block", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.window_ready() && t.log().item_of(Seq::FIRST).is_some())
    });
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
}
