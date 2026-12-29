#![cfg(test)]

use std::time::Duration;

use client_core::session_log::Drawn;
use gpui_kit::{AppContext as _, Modifiers, MouseMoveEvent, TestAppContext, point, px};
use protocol::event::{AgentRunState, ContentBlock, EventBody, TurnOutcome};
use protocol::model::{MessageId, Seq, SessionId, SessionStatus};
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use test_hub::events::{replied, text, turn_ending_with, user_prompt};
use test_hub::{AgentTurn, SUBMIT, TestHub};

use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace, wait_until};

fn stream_chunks(turn: &AgentTurn, msg_id: &MessageId, chunks: impl IntoIterator<Item = String>) -> String {
    turn.stream_block_start(msg_id, 0, BlockKind::Text, None);
    let mut full = String::new();
    for chunk in chunks {
        turn.stream_text(msg_id, 0, &chunk);
        full.push_str(&chunk);
    }
    full
}

fn finish_stream(turn: &mut AgentTurn, msg_id: MessageId, text: String, result: Option<String>) {
    let model = turn.settings().model.map(|m| m.as_str().to_string());
    turn.event(EventBody::Assistant {
        message_id: Some(msg_id.clone()),
        subagent: None,
        model,
        blocks: vec![ContentBlock::text(text)],
        first_index: Some(0),
    });
    turn.delta(StreamDelta {
        run: Some(turn.run),
        message_id: msg_id,
        subagent: None,
        change: DeltaChange::MessageStop,
    });
    if let Some(result) = result {
        turn.end(TurnOutcome::Success, Some(result));
    }
}

#[gpui_kit::test]
fn a_turn_streams_and_says_how_long_it_s_taken_until_it_ends_and_then_shows_once_as_recorded(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    // A reply that goes on until the test has seen it stream, and the working line.
    let done = hub.gate();
    let turn_done = done.clone();
    hub.queue_turn(move |mut turn| {
        let done = turn_done.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            let full = stream_chunks(&turn, &msg_id, (0..6).map(|i| format!("word{i} ")));
            assert!(turn.wait(&done).await);
            finish_stream(&mut turn, msg_id, full, Some("done".into()));
        }
    });
    ui.paste_text("stream");
    ui.press("enter");

    ui.wait("streaming text", |ui| {
        ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.streaming_text().contains("word5")))
    });
    ui.wait("the working line", |ui| ui.has("working-line"));
    assert_eq!(ui.session_status(), Some(SessionStatus::Running));
    done.open();
    ui.wait_idle_with("the finished message", |text| text.contains("word5"));
    assert!(ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.streaming_text().is_empty())));
    assert!(!ui.has("working-line"), "the working line goes with the turn");
    // The session's status and its log arrive separately, in either order.
    let ended = |ui: &Ui| ui.events().iter().find(|e| matches!(e.body, EventBody::TurnEnded { .. })).map(|e| e.seq);
    ui.wait("the end of the turn in the log", |ui| ended(ui).is_some());
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |t, _| {
        let Some(Drawn::End(end)) = t.log().drawn(t.row_count()) else { panic!("the chat's end is always there") };
        assert!(end.sending.is_empty() && end.waiting.is_empty());
    });
    assert_eq!(ui.shown("bubble/").len(), 1, "the recorded prompt is drawn once, with no pending copy");
    let prompts = ui.events().iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count();
    assert_eq!(prompts, 1);
    ui.click(gpui_kit::SharedString::from(format!("copy-reply/event/{}/0", ended(&ui).unwrap())));
    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("done"), "what the fake agent says its turn came to");
}

#[gpui_kit::test]
fn the_stop_button_stops_the_turn(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.queue_turn(|mut turn| async move {
        turn.say("go");
        turn.wait_cancel().await;
    });
    ui.paste_text("go");
    ui.press("enter");
    ui.wait("the agent to start", |ui| ui.assistant_text().contains("go"));
    ui.wait("the Stop button", |ui| {
        ui.session_status() == Some(SessionStatus::WaitingApproval)
            || ui.session_status() == Some(SessionStatus::Running)
    });
    ui.click("stop");
    ui.wait("the cancelled turn to end", |ui| {
        ui.session_status() == Some(SessionStatus::Idle)
            && ui
                .events()
                .iter()
                .any(|e| matches!(e.body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. }))
    });
}

#[gpui_kit::test]
fn a_reply_shows_all_of_itself_once_it_is_recorded_however_its_end_arrived(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let session = ui.active_chat();
    let transcript = ui.transcript().unwrap();
    let more = hub.gate();
    let turn_more = more.clone();
    hub.queue_turn(move |mut turn| {
        let more = turn_more.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            let mut full = stream_chunks(&turn, &msg_id, ["word0 ".to_string()]);
            assert!(turn.wait(&more).await);
            for chunk in ["word1 ", "word2 "] {
                turn.stream_text(&msg_id, 0, chunk);
                full.push_str(chunk);
            }
            finish_stream(&mut turn, msg_id, full, None);
        }
    });
    hub.connect("test").unwrap().session_prompt(&session, "stream", None).unwrap();
    // Drawn, rather than only in the session's log, which a separate thread fills ahead of what the app has drawn.
    ui.wait("the start of the reply to be drawn", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.kept_texts()).iter().any(|kept| kept.contains("word0"))
    });

    // The app doesn't run while these wait, so it takes in the rest of the reply and its record in one go. The hub
    // sends the end of the stream as soon as it's written, and the record once it's stored, so the turn is over
    // only once the app's log, which a separate thread fills, holds the record too.
    more.open();
    wait_for_the_whole_turn(&hub, &ui, &session);
    ui.wait_idle_with("the recorded reply", |text| text.contains("word2"));
    ui.settle(Duration::from_millis(16));

    let reply = ui.assistant_text();
    let shown = ui.cx.read_entity(&transcript, |t, _| t.kept_texts());
    assert!(shown.contains(&reply), "{reply:?} shows as {shown:?}");
}

#[gpui_kit::test]
fn a_long_reply_never_goes_blank_as_it_is_recorded(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let session = ui.active_chat();
    let transcript = ui.transcript().unwrap();
    // Over 5 KB in pieces of about 800 bytes, which is more than is parsed where it's drawn, going on until the test
    // has seen that much stream.
    let phrase = "the signal box keeps a ledger of every train that passes, and the lever frame holds each route clear \
        until the train has gone by, so the ledger says which train took which route, and this is part";
    let piece = format!("{}{phrase}", format!("{phrase} ").repeat(3));
    let done = hub.gate();
    let turn_done = done.clone();
    hub.queue_turn(move |mut turn| {
        let (done, piece) = (turn_done.clone(), piece.clone());
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            let full = stream_chunks(&turn, &msg_id, (0..8).map(|i| format!("{piece}{i} ")));
            assert!(turn.wait(&done).await);
            finish_stream(&mut turn, msg_id, full, None);
        }
    });
    hub.connect("test").unwrap().session_prompt(&session, "long", None).unwrap();
    ui.wait("the reply to stream", |ui| ui.cx.read_entity(&transcript, |t, _| t.streaming_text().len() > 5 * 1024));
    done.open();
    let last = wait_for_the_whole_turn(&hub, &ui, &session);
    // Before the transcript has caught up with the log, which has taken the reply from the end of the chat.
    ui.redraw();
    let shown = ui.cx.read_entity(&transcript, |t, _| t.row_count());
    assert!(shown <= last, "drawn from the log from before the turn ended, with the reply at the end of the chat");
    ui.wait_idle_with("the recorded reply", |text| text.contains("part3"));
    ui.settle(Duration::from_millis(16));

    let heights = ui.cx.read_entity(&transcript, |t, _| {
        let reply = |row: &usize| t.event_at(*row).is_some_and(|event| says(&event.body, "part3"));
        let row = (0..t.row_count()).find(reply).expect("the recorded reply");
        t.list().heights_measured(row)
    });
    let last = *heights.last().unwrap();
    let tall = heights.iter().position(|height| *height > last / 2.0).unwrap();
    assert!(tall + 1 < heights.len(), "it was drawn as it streamed, before it was parsed: {heights:?}");
    assert!(heights[tall..].iter().all(|height| *height > last / 2.0), "and never went blank after: {heights:?}");
}

/// The log can take a reply's record while a frame is drawn, which takes the reply from the end of the chat.
#[gpui_kit::test]
fn a_reply_recorded_while_a_frame_is_drawn_stays_at_the_end_for_that_frame(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let session = ui.active_chat();
    let transcript = ui.transcript().unwrap();
    let done = hub.gate();
    let turn_done = done.clone();
    hub.queue_turn(move |mut turn| {
        let done = turn_done.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            let full = stream_chunks(&turn, &msg_id, (0..3).map(|i| format!("word{i} ")));
            assert!(turn.wait(&done).await);
            finish_stream(&mut turn, msg_id, full, None);
        }
    });
    hub.connect("test").unwrap().session_prompt(&session, "stream", None).unwrap();
    ui.wait("the reply to be drawn", |ui| ui.cx.read_entity(&transcript, |t, _| t.all_as_copied().contains("word2")));
    done.open();
    wait_for_the_whole_turn(&hub, &ui, &session);

    let handle = ui.handle;
    ui.cx
        .update_window(handle, |_, window, cx| {
            transcript.update(cx, |t, cx| {
                t.start_a_frame();
                let end = t.list().row_count() - 1;
                t.draw_row_in_this_frame(end, window, cx);
            });
        })
        .unwrap();
    let copied = ui.cx.read_entity(&transcript, |t, _| t.all_as_copied());
    assert!(copied.contains("word2"), "the reply is still shown: {copied:?}");
}

/// Waits for the whole turn without letting the app run. Returns the row with the last of the turn.
fn wait_for_the_whole_turn(hub: &TestHub, ui: &Ui, session: &SessionId) -> usize {
    wait_until("the agent to say it's idle, after the turn's end", || {
        hub.session(session).is_some_and(|s| s.status == SessionStatus::Idle)
            && matches!(
                hub.events_from(session, Seq::default()).last().map(|e| &e.body),
                Some(EventBody::AgentState { state: AgentRunState::Idle })
            )
    });
    // Idle is a diagnostic. Wait for its save and the preceding reply without drawing another frame.
    let events = hub.events_from(session, Seq::default());
    let newest = events.last().unwrap();
    let reply = events.iter().rfind(|e| matches!(e.body, EventBody::Assistant { .. })).unwrap();
    let transcript = ui.transcript().unwrap();
    wait_until("the turn to reach the app", || {
        ui.cx.read_entity(&transcript, |t, _| t.has_saved(reply.seq, newest.seq))
    });
    ui.row_of(newest)
}

fn says(body: &EventBody, text: &str) -> bool {
    let EventBody::Assistant { blocks, .. } = body else { return false };
    blocks
        .iter()
        .any(|block| matches!(block, protocol::event::ContentBlock::Text { text: said, .. } if said.contains(text)))
}

fn turns(said: &[(&str, &str)]) -> Vec<EventBody> {
    let mut events = Vec::new();
    for (i, (prompt, reply)) in said.iter().enumerate() {
        turn_ending_with(&mut events, user_prompt(prompt), [text(&format!("msg-{i}"), reply)], replied(reply, 2, 0.01));
    }
    events
}

#[gpui_kit::test]
fn empty_prompts_are_not_sent(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("composer");

    ui.press("enter");
    ui.input("   ");
    ui.press("enter");

    ui.frame();
    assert_eq!(ui.composer_text(), "   ", "what's typed stays");
    assert!(ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.row_count() == 0)));
    assert_eq!(asked.count(SUBMIT), 0, "nothing was sent");
    assert_eq!(ui.view().latest_error(), None);
}

#[gpui_kit::test]
fn a_code_block_s_and_a_prompt_s_copy_buttons_show_while_they_re_hovered_and_copy_what_they_hold(
    cx: &mut TestAppContext,
) {
    // The fence is partway along the prompt's line, so only the reply has a code block, which runs to its end. The
    // longer prompt wraps onto several lines.
    let prompt = "whole:```python\nprint('Roundhouse')";
    let longer = "This longer prompt wraps onto several lines so its copy button must keep the same horizontal position \
                  as the shorter prompt above it.";
    let (hub, chat) =
        one_chat(SessionStatus::Idle, turns(&[(prompt, &prompt[6..]), (&format!("say:{longer}"), longer)]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the code block's Copy", |ui| ui.labelled("Copy code").len() == 1);
    let code_shown = |ui: &mut Ui| match &ui.labelled("Copy code")[..] {
        [copy] => copy.visible(),
        found => panic!("{} buttons to copy code", found.len()),
    };
    let button = ui.labelled("Copy code")[0].bounds();
    let moved = |ui: &mut Ui, position| {
        ui.send(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() });
    };

    moved(&mut ui, point(px(1.0), px(1.0)));
    assert!(!code_shown(&mut ui), "the code's Copy is hidden while the block isn't hovered");
    // On the code's first line, to the left of the button and under it.
    moved(&mut ui, button.bottom_left() + point(px(-40.0), px(12.0)));
    assert!(code_shown(&mut ui), "and shown while it is");
    ui.click_labelled("Copy code", 0);
    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("print('Roundhouse')"));
    let transcript = ui.transcript().expect("the chat");
    assert_eq!(ui.cx.read_entity(&transcript, |t, _| t.as_copied()), "", "nothing's selected");

    a_prompt_s_copy_button_overlaps_its_corner_and_copies_it(&mut ui, prompt);

    let buttons = ui.labelled("Copy prompt");
    assert_eq!(buttons.len(), 2);
    assert_eq!(buttons[0].bounds().right(), buttons[1].bounds().right(), "different lengths keep Copy aligned");
}

fn a_prompt_s_copy_button_overlaps_its_corner_and_copies_it(ui: &mut Ui, prompt: &str) {
    let shown = |ui: &mut Ui| match &ui.labelled("Copy prompt")[..] {
        [copy, _] => copy.visible(),
        found => panic!("{} buttons to copy a prompt", found.len()),
    };
    let [bubble, _] = &ui.shown("bubble/")[..] else { panic!("two prompts") };
    let [reply, _] = &ui.shown("copy-reply/")[..] else { panic!("two finished turns") };
    let [copy, _] = &ui.shown("copy-prompt/")[..] else { panic!("a button to copy each prompt") };
    let (bubble, reply, copy) = (bubble.clone(), reply.clone(), copy.clone());

    ui.hover(reply.clone());
    assert!(!shown(ui), "the prompt's Copy is hidden while the prompt isn't hovered");
    let (bubble_bounds, reply_bounds, copy_bounds) =
        (ui.bounds(bubble.clone()), ui.bounds(reply.clone()), ui.bounds(copy.clone()));
    let [prompt_row, _] = &ui.shown("prompt-row/")[..] else { panic!("two prompt rows") };
    let row_bottom = ui.bounds(prompt_row.clone()).bottom();
    assert_eq!(row_bottom, bubble_bounds.bottom() + px(16.0), "only the usual gap");
    assert!(copy_bounds.bottom() <= row_bottom, "the hit target clears the reply below");
    assert_eq!(copy_bounds.center().y, bubble_bounds.bottom() - px(4.0), "one step above the corner");
    assert_eq!(copy_bounds.center().x, bubble_bounds.right(), "centred on its right edge");
    ui.hover(bubble.clone());
    assert!(shown(ui), "shown while it is");
    assert_eq!(ui.bounds(reply.clone()), reply_bounds, "showing it moves nothing below");
    let gap = point(copy_bounds.center().x, bubble_bounds.bottom() + px(1.0));
    ui.send(MouseMoveEvent { position: gap, pressed_button: None, modifiers: Modifiers::default() });
    assert!(shown(ui), "stays shown across the corner of the bubble");
    ui.hover(copy.clone());
    assert!(shown(ui), "and while the pointer's on it, outside the bubble");
    let outer_corner = copy_bounds.bottom_right() - point(px(2.0), px(2.0));
    ui.send(MouseMoveEvent { position: outer_corner, pressed_button: None, modifiers: Modifiers::default() });
    assert!(shown(ui), "including the edge of its hit target");
    assert_eq!(ui.bounds(bubble), bubble_bounds);
    assert_eq!(ui.bounds(copy), copy_bounds);
    assert_eq!(ui.bounds(reply), reply_bounds);
    ui.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before copy".to_string()));
    ui.click_at(outer_corner);

    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(prompt));
}

/// The `markdown` crate the kit parses with panics on some texts, which the agent can write.
#[gpui_kit::test]
fn a_reply_the_markdown_parser_panics_on_is_drawn_as_it_is_written(cx: &mut TestAppContext) {
    let reply = "a\n===\n---\nb\n===";
    let (hub, chat) = one_chat(SessionStatus::Idle, turns(&[(&format!("say:{reply}"), reply)]));

    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the reply to be drawn", |ui| {
        ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.kept_texts().iter().any(|text| text == reply)))
    });
}

#[gpui_kit::test]
fn a_prompt_with_inline_code_that_is_one_long_word_fills_and_stays_inside_its_bubble(cx: &mut TestAppContext) {
    let token = "0123456789abcdefghijklmnopqrstuvwxyz".repeat(4);
    let reply = format!("`{token}`");
    let (hub, chat) = one_chat(SessionStatus::Idle, turns(&[(&format!("say:{reply}"), &reply)]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the prompt", |ui| ui.shown("bubble/").len() == 1);

    let [bubble] = &ui.shown("bubble/")[..] else { panic!("one prompt") };
    let [prompt_row] = &ui.shown("prompt-row/")[..] else { panic!("one prompt row") };
    let (bubble_bounds, row_bounds) = (ui.bounds(bubble.clone()), ui.bounds(prompt_row.clone()));
    // Prompts cap at 80% of the column.
    assert!(
        bubble_bounds.size.width > row_bounds.size.width * 0.7,
        "the wrapped inline code uses the bubble's width: {bubble_bounds:?} in {row_bounds:?}"
    );
    let transcript = ui.transcript().unwrap();
    let leaves = ui.cx.read_entity(&transcript, |t, _| t.drawn_leaf_bounds());
    let prompt_leaf = leaves[0];
    assert!(
        prompt_leaf.top() >= bubble_bounds.top() && prompt_leaf.bottom() <= bubble_bounds.bottom(),
        "every line of the inline code stays inside the bubble: {prompt_leaf:?} vs {bubble_bounds:?}"
    );
}
