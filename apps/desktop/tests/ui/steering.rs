#![cfg(test)]

use client_core::session_log::PromptState;
use gpui_kit::{AppContext as _, Pixels, TestAppContext};
use protocol::client::chat_view::ChatStatus;
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::{MessageId, Seq, SessionId, SessionStatus};
use protocol::prompt::Prompt;
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use test_hub::{AgentGate, TestHub};

use crate::queue::queued;
use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace, top, wait_until};

pub(crate) fn working(hub: &TestHub, ui: &mut Ui) -> AgentGate {
    let done = hub.hold_turn();
    start_working(ui);
    done
}

pub(crate) fn start_working(ui: &mut Ui) {
    ui.paste_text("work");
    ui.press("enter");
    ui.wait("the agent to start working", |ui| ui.agent_works());
}

#[gpui_kit::test]
fn editing_an_unconfirmed_prompt_puts_it_before_the_draft_without_sending_it(cx: &mut TestAppContext) {
    let events = vec![
        test_hub::events::user_prompt("First"),
        EventBody::PromptUnconfirmed { prompt: Seq::FIRST, withdrawn: false },
    ];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.paste_text("Next");
    let notes = ui.shown("prompt-note/");
    assert_eq!(notes.len(), 1);
    assert_eq!(ui.label(notes[0].clone()).as_deref(), Some("Couldn’t confirm delivery. The agent may have read this."));

    ui.click_labelled("Edit and resend", 0);
    ui.wait("the prompt in the composer", |ui| ui.composer_text() == "First\n\nNext");
    assert_eq!(hub.asked().count(test_hub::SUBMIT), 0);
}

#[gpui_kit::test]
fn while_stopping_enter_keeps_the_draft_and_cmd_enter_queues_it(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let finish = hub.hold_stop();
    start_working(&mut ui);
    ui.paste_text("say:later");
    ui.attach_a_file("notes.txt", "review");
    ui.press("secondary-.");
    let stopping = |ui: &Ui| ui.chat_view().is_some_and(|view| view.status == ChatStatus::Stopping(None));
    ui.wait("Stop to begin", |ui| stopping(ui));

    ui.press("enter");
    ui.wait_for_commands();
    assert_eq!(ui.composer_text(), "say:later");
    assert_eq!(ui.attached(), ["notes.txt"]);
    assert!(ui.view().latest_error().is_none());
    assert!(queued(&ui).is_empty());

    ui.press("secondary-enter");
    ui.wait("the draft to be queued with its file", |ui| {
        queued(ui).first().is_some_and(|p| p.prompt.text == "say:later" && p.prompt.files.len() == 1)
    });
    assert!(stopping(&ui));
    drop(finish);
    ui.wait_for_stop();
    ui.paste_text("say:now");
    ui.press("enter");
    ui.wait_idle_with("both answers", |text| text.contains("now") && text.contains("later"));
}

#[gpui_kit::test]
fn enter_while_the_agent_works_steers_it_and_the_prompt_waits_until_its_taken(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    // Its own gate, so the agent is still working once it has taken the steering prompt.
    let (first, second) = (hub.gate(), hub.gate());
    let (turn_first, turn_second) = (first.clone(), second.clone());
    hub.queue_turn(move |mut turn| {
        let (first, second) = (turn_first.clone(), turn_second.clone());
        async move {
            assert!(turn.wait(&first).await);
            assert!(turn.next_steer().await.is_some());
            assert!(turn.wait(&second).await);
            turn.say("steered");
        }
    });
    start_working(&mut ui);

    ui.paste_text("say:steered");
    ui.press("enter");

    let transcript = ui.transcript().unwrap();
    let prompt = |ui: &Ui| {
        ui.events().into_iter().find(
            |e| matches!(&e.body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text.ends_with("steered")),
        )
    };
    ui.wait("the prompt to be recorded", |ui| prompt(ui).is_some());
    let seq = prompt(&ui).unwrap().seq;
    let state = |ui: &Ui| ui.cx.read_entity(&transcript, |t, _| t.prompt_state_at(t.log().row_of(seq)?));
    assert_eq!(state(&ui), Some(PromptState::Waiting));
    assert!(queued(&ui).is_empty(), "steered, not queued");
    first.open();
    ui.wait("the agent to take it", |ui| state(ui) == Some(PromptState::Taken));
    let ended = ui.events().iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. }));
    assert!(!ended, "taken because the agent said so, not because the turn is over");
    second.open();
    ui.wait_idle_with("the steered answer", |text| text.contains("steered"));
}

/// The log can settle a prompt while a frame is drawn, after a row has drawn it where it waited.
#[gpui_kit::test]
fn a_prompt_taken_while_a_frame_is_drawn_is_drawn_once_in_that_frame(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let first = hub.gate();
    let turn_first = first.clone();
    hub.queue_turn(move |mut turn| {
        let first = turn_first.clone();
        async move {
            assert!(turn.wait(&first).await);
            assert!(turn.next_steer().await.is_some());
            turn.say("steered");
        }
    });
    start_working(&mut ui);
    ui.paste_text("say:steered");
    ui.press("enter");
    let transcript = ui.transcript().unwrap();
    let sent =
        |e: &&SessionEvent| matches!(&e.body, EventBody::UserPrompt { prompt, .. } if prompt.text == "say:steered");
    ui.wait("the prompt to be recorded", |ui| ui.events().iter().any(|e| sent(&e)));
    let sent = ui.events().iter().find(sent).cloned().unwrap();
    let chat = ui.active_chat();
    let original = hub.events_from(&chat, sent.seq).into_iter().next().unwrap();
    let own = ui.row_of(&original);
    let handle = ui.handle;

    ui.cx
        .update_window(handle, |_, window, cx| {
            transcript.update(cx, |t, cx| {
                t.start_a_frame();
                let end = t.list().row_count() - 1;
                for row in [own, end] {
                    t.draw_row_in_this_frame(row, window, cx);
                }
            });
        })
        .unwrap();
    first.open();
    let taken = taking(&hub, &chat, sent.seq);
    let row = ui.row_of(&taken);
    wait_until("the app's log to have where the agent took it", || {
        ui.cx.read_entity(&transcript, |t, _| {
            t.prompt_state_at(row) == Some(PromptState::Taken) && t.event_at(row).is_some_and(|e| e.seq == sent.seq)
        })
    });
    ui.cx
        .update_window(handle, |_, window, cx| transcript.update(cx, |t, cx| t.draw_row_in_this_frame(row, window, cx)))
        .unwrap();
    let copied = ui.cx.read_entity(&transcript, |t, _| t.all_as_copied());
    assert_eq!(copied.matches("say:steered").count(), 1, "drawn once in that frame: {copied:?}");

    ui.wait_idle_with("the steered answer", |text| text.contains("steered"));
    let copied = ui.cx.read_entity(&transcript, |t, _| t.all_as_copied());
    assert_eq!(copied.matches("say:steered").count(), 1, "and where it was taken after: {copied:?}");
}

fn taking(hub: &TestHub, chat: &SessionId, prompt: Seq) -> SessionEvent {
    let took = |e: &SessionEvent| matches!(e.body, EventBody::PromptTaken { prompt: of } if of == prompt);
    let taken = || hub.events_from(chat, Seq::default()).into_iter().find(took);
    wait_until("the agent to take the prompt", || taken().is_some());
    taken().unwrap()
}

fn lowest(ui: &mut Ui, part: &str) -> Pixels {
    let drawn = ui.shown(part);
    drawn.into_iter().map(|id| top(ui, id)).max_by(|a, b| a.partial_cmp(b).unwrap()).unwrap()
}

fn under_the_thought(ui: &mut Ui) -> bool {
    lowest(ui, "bubble/") > lowest(ui, "thinking/")
}

fn queue_thinking_then_steer(hub: &TestHub) -> AgentGate {
    let thought = hub.gate();
    let turn_thought = thought.clone();
    hub.queue_turn(move |mut turn| {
        let thought = turn_thought.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg_id, 0, BlockKind::Thinking, None);
            let mut full = String::new();
            for i in 0..4 {
                let chunk = format!("idea{i} ");
                turn.stream_thinking(&msg_id, 0, &chunk);
                full.push_str(&chunk);
            }
            assert!(turn.wait(&thought).await);
            let model = turn.settings().model.map(|m| m.as_str().to_string());
            turn.event(EventBody::Assistant {
                message_id: Some(msg_id.clone()),
                subagent: None,
                model,
                blocks: vec![ContentBlock::Thinking { text: full }],
                first_index: Some(0),
            });
            turn.delta(StreamDelta {
                run: Some(turn.run),
                message_id: msg_id,
                subagent: None,
                change: DeltaChange::MessageStop,
            });
            assert!(turn.next_steer().await.is_some());
            turn.say("steered");
        }
    });
    thought
}

/// The thought began before the prompt came, so it's recorded after it, but the agent reads the prompt after the
/// thought.
#[gpui_kit::test]
fn a_prompt_sent_while_the_agent_thinks_is_drawn_under_the_thought(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let transcript = ui.transcript().unwrap();
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    let thought = queue_thinking_then_steer(&hub);
    ui.paste_text("think");
    ui.press("enter");
    let thinking = |ui: &Ui, so_far: &str| ui.cx.read_entity(&transcript, |t, _| t.streaming_text().contains(so_far));
    ui.wait("the thought to stream", |ui| thinking(ui, "idea3"));

    ui.paste_text("say:steered");
    ui.press("enter");

    assert!(under_the_thought(&mut ui), "as soon as it's sent, under the thought as it streams");
    let recorded = |ui: &Ui| {
        let events = ui.events();
        let prompt = events.iter().find(
            |e| matches!(&e.body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text == "say:steered"),
        );
        prompt.map(|event| {
            let row = ui.row_of(event);
            ui.cx.read_entity(&transcript, |t, _| t.prompt_state_at(row))
        })
    };
    ui.wait("the prompt to be recorded", |ui| recorded(ui).is_some());
    assert_eq!(recorded(&ui), Some(Some(PromptState::Waiting)));
    assert!(thinking(&ui, "idea"), "still thinking");
    assert!(under_the_thought(&mut ui), "recorded, and waiting under the thought as it streams");
    thought.open();
    ui.wait("the agent to take it", |ui| recorded(ui) == Some(Some(PromptState::Taken)));
    assert!(under_the_thought(&mut ui), "taken, after the thought");
    ui.wait_idle_with("the steered answer", |text| text.contains("steered"));
    assert!(under_the_thought(&mut ui), "and once the turn is over");
}
