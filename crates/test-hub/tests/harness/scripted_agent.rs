use client_core::{Hub, View};
use protocol::capability::calls::CallOutput;
use protocol::client::chat_controls::ChatStatus;
use protocol::client::window::PromptState;
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::fixtures::events::typed_result;
use protocol::model::Seq;
use protocol::worker::executions::WorkerEvent;
use serde_json::json;
use test_hub::{ExecutionCommand, TestHub, Turn, block_on, scripted_capabilities};

#[test]
fn scripted_agent_runs_a_simple_turn_through_real_hub() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        assert_eq!(turn.text(), "hello");
        turn.say("hello world");
    });
    client.chat_prompt(&chat, "hello", None).unwrap();
    waiting::thread::wait("first turn completes", || {
        hub.meta(&chat).reading.reply_seq.get() > 0 && hub.controls(&chat).activity.status == ChatStatus::Idle
    });
    let events = hub.events_from(&chat, Seq::default());
    assert!(events.iter().any(|e| matches!(
        &e.body,
        EventBody::Assistant { blocks, .. }
            if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text == "hello world"))
    )));
    let caps = scripted_capabilities();
    let breaches = protocol::capability::laws::check(&events, |_| &caps);
    assert!(breaches.is_empty(), "capability law breaches: {breaches:#?}");
}

#[test]
fn scripted_agent_holds_turn_on_gate_until_opened() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    let gate = hub.gate();
    let turn_gate = gate.clone();
    hub.queue_turn(move |mut turn| {
        let gate = turn_gate.clone();
        async move {
            assert!(turn.wait(&gate).await);
            turn.say("released");
        }
    });
    client.chat_prompt(&chat, "wait for it", None).unwrap();
    waiting::thread::wait("gated turn running", || hub.controls(&chat).activity.status == ChatStatus::Working);
    gate.open();
    waiting::thread::wait("gated turn finishes", || {
        hub.events_from(&chat, Seq::default()).iter().any(|e| {
            matches!(
                &e.body,
                EventBody::Assistant { blocks, .. }
                    if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text == "released"))
            )
        })
    });
}

#[test]
fn a_scripted_agent_s_tool_call_reaches_the_hub() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        let option = |label| json!({"label": label, "description": "", "body": ""});
        let asked = json!({"title": "Holding a train", "context": "Wait a minute.", "questions": [
            {"header": "Holding", "question": "Where?", "options": [option("Signal"), option("Train")]},
        ]});
        let made = turn.call_tool("propose", asked).await.expect("the hub takes the proposal");
        turn.say(format!("Proposed {}", made["proposal"]));
    });
    client.chat_prompt(&chat, "propose", None).unwrap();
    waiting::thread::wait("proposal turn completes", || {
        hub.events_from(&chat, Seq::default()).iter().any(|e| matches!(
            &e.body,
            EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text.starts_with("Proposed ")))
        ))
    });
    let listed = test_hub::related_records(&client, &chat);
    assert_eq!(listed.proposals.len(), 1);
    assert_eq!(listed.proposals[0].current.proposed.title, "Holding a train");
}

#[test]
#[should_panic(expected = "ResultFollowsCall in chat")]
fn a_scripted_turn_no_agent_could_give_fails_its_test_as_its_hub_goes() {
    let hub = TestHub::scripted();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|turn| async move {
        turn.event(typed_result("never called", CallOutput::Words { text: "said".into() }, false));
    });
    client.chat_prompt(&chat, "hello", None).unwrap();
    waiting::thread::wait("the turn to end", || {
        let log = hub.events_from(&chat, Seq::default());
        log.iter().any(|event| matches!(event.body, EventBody::TurnEnded { .. }))
    });
}

#[test]
fn a_chat_seeded_at_work_stays_there_until_it_is_seeded_idle() {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let workspace = hub.workspace(&project, "elm");
    let seeded = hub.chat(&workspace, Turn::Working, Vec::new());
    assert_eq!(hub.controls(&seeded).activity.turn_started_at_ms, None);
    hub.working_for(&seeded, 4_000);
    assert_eq!(hub.controls(&seeded).activity.turn_started_at_ms, Some(test_hub::NOW_MS - 4_000));
    let edited = hub.chat(&workspace, Turn::Idle, Vec::new());
    hub.working(&edited);
    let client = hub.connect("test").unwrap();
    let app = Hub::caught_up_on(&client);
    for chat in [seeded, edited] {
        client.chat_queue(&chat, "next".into(), "Next").unwrap();
        waiting::thread::wait("the first title check", || !hub.events_from(&chat, Seq::default()).is_empty());
        let controls = hub.controls(&chat);
        assert_eq!(controls.activity.status, ChatStatus::Working);
        assert!(!controls.delivery.has_pending);
        assert_eq!(hub.queue(&chat).rows.len(), 1);
        let events = hub.events_from(&chat, Seq::default());
        assert!(
            matches!(events.as_slice(), [ChatEvent { body: EventBody::ChatTitleChecked(_), .. }]),
            "only the title check goes in while the prompt waits: {events:?}"
        );

        hub.idle(&chat);
        let worker = hub.worker(&workspace);
        let feed = worker.executions();
        let asked = block_on(waiting::task::for_signal("the queued prompt to reach the worker", feed.commanded()));
        assert_eq!(asked.chat, chat);
        let ExecutionCommand::Deliver(prompt) = asked.command else { panic!("expected the queued prompt") };
        assert_eq!(prompt.prompt.text, "Next");
        let events = hub.events_from(&chat, Seq::default());
        assert!(
            events.iter().any(|e| matches!(&e.body, EventBody::UserPrompt { prompt, .. } if prompt.text == "Next"))
        );
        assert!(hub.controls(&chat).delivery.has_pending);
        assert!(hub.queue(&chat).rows.is_empty());
        let transcript = app.open_transcript(&chat, View::Own);
        waiting::thread::wait("the transcript to show the prompt on its way", || {
            transcript.read(|log| {
                if !log.complete() {
                    return false;
                }
                let [sent] = log.sent_prompts() else { panic!("one prompt on its way") };
                assert_eq!(sent.id, prompt.id);
                sent.state == PromptState::Sending
            })
        });

        feed.publish(&chat, WorkerEvent::PromptAccepted { prompt: prompt.id, run: prompt.opening.run });
        block_on(waiting::task::for_signal("the prompt acceptance", feed.recorded()));
        waiting::thread::wait("the transcript to show acceptance", || {
            transcript.read(|log| log.sent_prompts().is_empty())
        });
        assert!(!hub.controls(&chat).delivery.has_pending);
        assert!(hub.queue(&chat).rows.is_empty());
    }
}
