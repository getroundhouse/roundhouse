#![cfg(test)]

use protocol::event::{ChatEvent, EventBody};

use crate::support::{Gate, TestDaemon, assistant_text};

/// Nothing of it is recorded, and its answer coming ends it, for the hub and the client alike.
#[test]
fn a_request_being_tried_again_is_in_the_tail_until_the_agent_answers() {
    use protocol::tail::Retrying;

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let hub = daemon.hub();
    let open = hub.hub().open_transcript(&chat.id, client_core::View::Own);
    let answer = Gate::new(&daemon, "answer");
    client.chat_prompt(&chat.id, &format!("retry-until:{answer}; say:answered"), None).unwrap();

    let retrying = waiting::thread::wait_ok(|| open.read(|log| log.tail().retrying).ok_or("the retry in the tail"));
    assert_eq!(
        Retrying { run: None, ..retrying },
        Retrying { run: None, attempt: 2, of: Some(10), status: Some(503), delay_ms: Some(1_204) }
    );
    assert!(retrying.run.is_some(), "the hub says whose");
    answer.open();
    crate::support::wait_until("the retry to end", || open.read(|log| log.tail().retrying.is_none()));

    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    assert_eq!(assistant_text(&events), "answered");
    let kept = |e: &ChatEvent| matches!(&e.body, EventBody::AgentOther { kind, .. } if kind == "system/api_retry");
    assert!(!events.iter().any(kept), "nothing of it is recorded");
}
