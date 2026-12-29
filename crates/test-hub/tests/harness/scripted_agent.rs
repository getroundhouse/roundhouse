use client_core::SubscriptionItem;
use protocol::capability::calls::CallOutput;
use protocol::client::listed::Listed;
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::fixtures::events::typed_result;
use protocol::model::{Seq, SessionStatus};
use serde_json::json;
use test_hub::{TestHub, scripted_capabilities};

#[test]
fn scripted_agent_runs_a_simple_turn_through_real_hub() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        assert_eq!(turn.text(), "hello");
        turn.say("hello world");
    });
    client.session_prompt(&chat, "hello", None).unwrap();
    waiting::thread::wait("first turn completes", || {
        hub.session(&chat).is_some_and(|s| s.status == SessionStatus::Idle && s.reply_seq.get() > 0)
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
    let chat = hub.chat(&ws, SessionStatus::Idle, Vec::new());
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
    client.session_prompt(&chat, "wait for it", None).unwrap();
    waiting::thread::wait("gated turn running", || {
        hub.session(&chat).is_some_and(|s| s.status == SessionStatus::Running)
    });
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
    let chat = hub.chat(&ws, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        let option = |label| json!({"label": label, "description": "", "body": ""});
        let asked = json!({"title": "Holding a train", "context": "Wait a minute.", "questions": [
            {"header": "Holding", "question": "Where?", "options": [option("Signal"), option("Train")]},
        ]});
        let made = turn.call_tool("propose", asked).await.expect("the hub takes the proposal");
        turn.say(format!("Proposed {}", made["proposal"]));
    });
    client.session_prompt(&chat, "propose", None).unwrap();
    waiting::thread::wait("proposal turn completes", || {
        hub.events_from(&chat, Seq::default()).iter().any(|e| matches!(
            &e.body,
            EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text.starts_with("Proposed ")))
        ))
    });
    let session_sub = client.follow_session(&chat, Seq::default()).unwrap();
    let SubscriptionItem::Listed(listed) = session_sub.items.recv_timeout(waiting::LIMIT).unwrap() else {
        panic!("expected Listed");
    };
    let Listed::Session(listed) = *listed else { panic!("expected Listed::Session") };
    assert_eq!(listed.proposals.len(), 1);
    assert_eq!(listed.proposals[0].current.proposed.title, "Holding a train");
}

#[test]
#[should_panic(expected = "ResultFollowsCall in session")]
fn a_scripted_turn_no_agent_could_give_fails_its_test_as_its_hub_goes() {
    let hub = TestHub::scripted();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|turn| async move {
        turn.event(typed_result("never called", CallOutput::Words { text: "said".into() }, false));
    });
    client.session_prompt(&chat, "hello", None).unwrap();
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
    let seeded = hub.chat(&workspace, SessionStatus::Running, Vec::new());
    let edited = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    // The hub has the chat's worker by now, which said it ran nothing.
    hub.update_session(&edited, |session| session.status = SessionStatus::Running);
    let client = hub.connect("test").unwrap();
    for chat in [seeded, edited] {
        client.session_queue(&chat, "next".into(), "Next").unwrap();
        waiting::thread::wait("the first title check", || !hub.events_from(&chat, Seq::default()).is_empty());
        let session = hub.session(&chat).unwrap();
        assert_eq!((session.status, session.queued.len()), (SessionStatus::Running, 1));
        let events = hub.events_from(&chat, Seq::default());
        assert!(
            matches!(events.as_slice(), [SessionEvent { body: EventBody::ChatTitleChecked(_), .. }]),
            "only the title check goes in while the prompt waits: {events:?}"
        );

        hub.update_session(&chat, |session| session.status = SessionStatus::Idle);
        waiting::thread::wait("the prompt to go", || hub.session(&chat).unwrap().queued.is_empty());
        let events = hub.events_from(&chat, Seq::default());
        assert!(
            events.iter().any(|e| matches!(&e.body, EventBody::UserPrompt { prompt, .. } if prompt.text == "Next"))
        );
    }
}
