//! What the agent writes moves as the hub records it, so this runs on a real in-memory hub with a scripted agent.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Bounds, Entity, Pixels, TestAppContext};
use protocol::event::{AgentRunState, ContentBlock, EventBody};
use protocol::model::{MessageId, Seq, SessionId, SessionStatus};
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use test_hub::TestHub;
use transcript::Transcript;

use super::super::wait_for_the_list_to_settle;
use super::kinds::thought;
use super::{LAST, click, copy, everything, on_the_end_of_the_chat, on_the_reply_saying, shift_click, tail};
use crate::support::{Ui, open_on_the_chat, wait_until};

/// One chat, in two steps: a reply being written, and then a prompt sent while the agent thinks, which waits at the
/// end of the chat until the agent takes it.
#[gpui_kit::test]
fn what_the_agent_is_writing_and_a_prompt_it_has_not_read_are_selected_with_the_rest_and_once_recorded(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let session = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.queue_turn(|mut turn| async move {
        turn.say(LAST);
    });
    hub.connect("test").unwrap().session_prompt(&session, &format!("say:{LAST}"), None).unwrap();
    wait_for_turn_idle(&hub, &session);
    let mut ui = open_on_the_chat(cx, &hub, &session);
    let window = settled_on(&mut ui, &hub, &session);

    what_the_agent_is_writing(&mut ui, &hub, &session, window);
    a_prompt_the_agent_has_not_read(&mut ui, &hub, &session);
}

fn what_the_agent_is_writing(ui: &mut Ui<'_>, hub: &TestHub, session: &SessionId, window: Bounds<Pixels>) {
    let transcript = ui.transcript().unwrap();
    let reply_done = hub.gate();
    let turn_done = reply_done.clone();
    hub.queue_turn(move |mut turn| {
        let done = turn_done.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg_id, 0, BlockKind::Text, None);
            let mut full = String::new();
            for i in 0..4 {
                let chunk = format!("word{i} ");
                turn.stream_text(&msg_id, 0, &chunk);
                full.push_str(&chunk);
            }
            assert!(turn.wait(&done).await);
            let model = turn.settings().model.map(|m| m.as_str().to_string());
            turn.event(EventBody::Assistant {
                message_id: Some(msg_id.clone()),
                subagent: None,
                model,
                blocks: vec![ContentBlock::Text { text: full, images: Vec::new() }],
                first_index: Some(0),
            });
            turn.delta(StreamDelta {
                run: Some(turn.run),
                message_id: msg_id,
                subagent: None,
                change: DeltaChange::MessageStop,
            });
        }
    });
    let writing_slowly = "write slowly";
    hub.connect("test").unwrap().session_prompt(session, writing_slowly, None).unwrap();
    ui.wait("writing: the start of the reply to be drawn", |ui| drawn(ui, &transcript, "word3"));

    let on_it = on_the_reply_saying(ui, window, LAST);
    let all = everything(ui, on_it);
    let (on_it, writing) = (on_the_reply_saying(ui, window, LAST), on_the_end_of_the_chat(ui, window));
    click(ui, on_it, 1);
    shift_click(ui, writing);
    let some = copy(ui);
    let unrecorded = still_writing(ui, &transcript);
    reply_done.open();
    wait_for_turn_idle(hub, session);
    ui.wait_idle_with("writing: the recorded reply", |text| text.contains("word3"));
    settled_on(ui, hub, session);
    let recorded = copy(ui);

    let start = format!("say:{LAST}\n\n{LAST}\n\n{writing_slowly}\n\nword0 word1 word2 word3");
    assert!(unrecorded, "the reply was still being written, so that's what was selected");
    assert!(all.starts_with(&start), "what it's written so far, after the rest: {:?}", tail(&all));
    let into = some.rsplit("\n\n").next().unwrap();
    assert!(!into.is_empty() && "word0 word1".starts_with(into), "a little of it: {:?}", tail(&some));
    assert_eq!(recorded, some, "the same, once it's recorded");
}

fn a_prompt_the_agent_has_not_read(ui: &mut Ui<'_>, hub: &TestHub, session: &SessionId) {
    let transcript = ui.transcript().unwrap();
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));
    let window = settled_on(ui, hub, session);
    let thought_done = queue_thought_then_sidings(hub);
    let thinking = "think slowly";
    ui.click("composer");
    ui.paste_text(thinking);
    ui.press("enter");
    ui.wait("waiting: the thought to be drawn as it's written", |ui| drawn(ui, &transcript, "idea3"));
    let steered = "say:Then the sidings.";
    ui.paste_text(steered);
    ui.press("enter");
    ui.wait("waiting: the prompt to be drawn at the end", |ui| drawn(ui, &transcript, steered));

    let on_it = on_the_reply_saying(ui, window, LAST);
    let waiting = everything(ui, on_it);
    let untaken = still_writing(ui, &transcript);
    thought_done.open();
    ui.wait_idle_with("waiting: the answer", |text| text.contains("Then the sidings."));
    let window = settled_on(ui, hub, session);
    let taken = copy(ui);
    let on_it = on_the_reply_saying(ui, window, "Then the sidings.");
    let all = everything(ui, on_it);

    assert!(untaken, "the agent was still thinking, so the prompt was waiting");
    let started = format!("\n\n{thinking}\n\nidea0 idea1 idea2 idea3");
    let Some(before) = waiting.find(&started) else { panic!("the thought: {:?}", tail(&waiting)) };
    assert!(waiting.ends_with(&format!("\n\n{steered}")), "then the prompt: {:?}", tail(&waiting));
    // Drawn, the thought doesn't end with the space it was recorded with.
    let thought = thought(ui);
    let thought = thought.trim_end();
    assert!(taken.contains(thought), "all of the thought, once it's done: {:?}", tail(&taken));
    assert!(taken.ends_with(&format!("\n\n{steered}")), "then the prompt, where it was taken: {:?}", tail(&taken));
    let answered = format!("{}\n\n{thinking}\n\n{thought}\n\n{steered}\n\nThen the sidings.", &waiting[..before]);
    assert_eq!(all, answered, "and a new selection of everything has it there, in the order they're drawn");
}

fn queue_thought_then_sidings(hub: &TestHub) -> test_hub::AgentGate {
    let thought_done = hub.gate();
    let turn_done = thought_done.clone();
    hub.queue_turn(move |mut turn| {
        let done = turn_done.clone();
        async move {
            let msg_id = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg_id, 0, BlockKind::Thinking, None);
            let mut full = String::new();
            for i in 0..4 {
                let chunk = format!("idea{i} ");
                turn.stream_thinking(&msg_id, 0, &chunk);
                full.push_str(&chunk);
            }
            assert!(turn.wait(&done).await);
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
            turn.say("Then the sidings.");
        }
    });
    thought_done
}

fn wait_for_turn_idle(hub: &TestHub, session: &SessionId) {
    wait_until("the agent to say it's idle, after the turn's end", || {
        hub.session(session).is_some_and(|s| s.status == SessionStatus::Idle)
            && matches!(
                hub.events_from(session, Seq::default()).last().map(|e| &e.body),
                Some(EventBody::AgentState { state: AgentRunState::Idle })
            )
    });
}

fn settled_on(ui: &mut Ui<'_>, hub: &TestHub, session: &SessionId) -> Bounds<Pixels> {
    let newest = hub.events_from(session, Seq::default()).pop().unwrap();
    let last = ui.row_of(&newest);
    wait_for_the_list_to_settle(ui, last);
    ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap()
}

fn still_writing(ui: &Ui<'_>, transcript: &Entity<Transcript>) -> bool {
    ui.cx.read_entity(transcript, |t, _| !t.streaming_text().is_empty())
}

fn drawn(ui: &Ui<'_>, transcript: &Entity<Transcript>, text: &str) -> bool {
    ui.cx.read_entity(transcript, |t, _| t.kept_texts()).iter().any(|kept| kept.contains(text))
}
