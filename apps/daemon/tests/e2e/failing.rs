#![cfg(test)]

use protocol::event::{EventBody, SessionEvent};

use crate::support::{Gate, TestDaemon, assistant_text, wait_for_turn_end};

/// Nothing of it is recorded, and its answer coming ends it, for the hub and the client alike.
#[test]
fn a_request_being_tried_again_is_in_the_tail_until_the_agent_answers() {
    use client_core::SubscriptionItem;
    use protocol::model::Seq;
    use protocol::tail::{Retrying, Tail};

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let answer = Gate::new(&daemon, "answer");
    client.session_prompt(&session.id, &format!("retry-until:{answer}; say:answered"), None).unwrap();

    let follow = |tail: &mut Tail, until: fn(&Tail) -> bool| {
        while !until(tail) {
            match subscription.items.recv_timeout(crate::support::TIMEOUT).expect("more of the session") {
                SubscriptionItem::Event(event) => tail.on_event(event.seq, event.run, &event.body),
                SubscriptionItem::Delta(delta) => tail.apply(&delta),
                SubscriptionItem::Tail(snapshot) => *tail = snapshot,
                SubscriptionItem::Notice(_)
                | SubscriptionItem::Listed(_)
                | SubscriptionItem::Terminal(_)
                | SubscriptionItem::TerminalPicture(_) => {}
            }
        }
    };
    let mut tail = Tail::default();
    follow(&mut tail, |tail| tail.retrying.is_some());
    let retrying = tail.retrying.unwrap();
    assert_eq!(
        Retrying { run: None, ..retrying },
        Retrying { run: None, attempt: 2, of: Some(10), status: Some(503), delay_ms: Some(1_204) }
    );
    assert!(retrying.run.is_some(), "the hub says whose");
    answer.open();
    follow(&mut tail, |tail| tail.retrying.is_none());

    let events = wait_for_turn_end(&client, &session.id, 1);
    assert_eq!(assistant_text(&events), "answered");
    let kept = |e: &SessionEvent| matches!(&e.body, EventBody::AgentOther { kind, .. } if kind == "system/api_retry");
    assert!(!events.iter().any(kept), "nothing of it is recorded");
}
