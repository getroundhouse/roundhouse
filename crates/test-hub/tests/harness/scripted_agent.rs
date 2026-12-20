use std::time::Duration;

use client_core::SubscriptionItem;
use protocol::client::listed::Listed;
use protocol::event::{ContentBlock, EventBody, ExitReason};
use protocol::model::{OptionPlace, ProposalOption, ProposalQuestion, Proposed, Recommendation, Seq, SessionStatus};
use protocol::worker::Propose;
use test_hub::{TestHub, scripted_capabilities};

const WAIT: Duration = Duration::from_secs(5);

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
    waiting::thread::until(WAIT, "first turn completes", || {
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
    waiting::thread::until(WAIT, "gated turn running", || {
        hub.session(&chat).is_some_and(|s| s.status == SessionStatus::Running)
    });
    gate.open();
    waiting::thread::until(WAIT, "gated turn finishes", || {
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
fn scripted_agent_submits_typed_proposal_ask_to_real_hub() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        let asked = Propose {
            key: turn.next_id("ask").into(),
            call: Some(turn.next_id("call").into()),
            proposed: Proposed {
                title: "Holding a train".into(),
                context: "Wait a minute.".into(),
                questions: vec![ProposalQuestion {
                    header: "Holding".into(),
                    text: "Where?".into(),
                    details: String::new(),
                    options: vec![
                        ProposalOption {
                            label: "Signal".into(),
                            description: String::new(),
                            body: String::new(),
                            letter: None,
                        },
                        ProposalOption {
                            label: "Train".into(),
                            description: String::new(),
                            body: String::new(),
                            letter: None,
                        },
                    ],
                    recommended: Some(Recommendation { option: OptionPlace(0), why: "Survives.".into() }),
                }],
            },
            images: Vec::new(),
            attachments: Vec::new(),
        };
        let record = turn.ask_hub(asked).await.expect("hub accepts proposal");
        turn.say(format!("Proposed {}", record.proposal.id));
    });
    client.session_prompt(&chat, "propose", None).unwrap();
    waiting::thread::until(WAIT, "proposal turn completes", || {
        hub.events_from(&chat, Seq::default()).iter().any(|e| matches!(
            &e.body,
            EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text.starts_with("Proposed ")))
        ))
    });
    let session_sub = client.follow_session(&chat, Seq::default()).unwrap();
    let SubscriptionItem::Listed(listed) = session_sub.items.recv_timeout(WAIT).unwrap() else {
        panic!("expected Listed");
    };
    let Listed::Session(listed) = *listed else { panic!("expected Listed::Session") };
    assert_eq!(listed.proposals.len(), 1);
    assert_eq!(listed.proposals[0].current.proposed.title, "Holding a train");
}

#[test]
#[should_panic(expected = "NothingAfterExit in session")]
fn a_scripted_turn_no_agent_could_give_fails_its_test_as_its_hub_goes() {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let ws = hub.workspace(&project, "ledger");
    let chat = hub.chat(&ws, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();

    hub.queue_turn(|mut turn| async move {
        turn.event(EventBody::AgentExited {
            reason: ExitReason::Unexpected,
            code: Some(1),
            signal: None,
            stderr_tail: Vec::new(),
        });
        turn.say("after it exited");
    });
    client.session_prompt(&chat, "hello", None).unwrap();
    waiting::thread::until(WAIT, "what it said after it exited", || {
        hub.events_from(&chat, Seq::default()).iter().any(|e| {
            matches!(&e.body, EventBody::Assistant { blocks, .. }
                if blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if text == "after it exited")))
        })
    });
}
