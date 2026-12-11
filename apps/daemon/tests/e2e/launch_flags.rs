#![cfg(test)]

use protocol::event::EventBody;

use crate::support::{TestDaemon, assistant_text, wait_for_turn_end};

#[test]
fn a_deleted_conversation_starts_fresh_with_a_warning() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:first", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    drop(client);
    daemon.stop_hub();
    // The hub thinks this conversation exists, because it saw it open.
    std::fs::remove_file(daemon.agent_state().join(session.id.as_str())).unwrap();

    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "say:second", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);
    assert!(assistant_text(&events).ends_with("second"));
    let warned =
        events.iter().any(|e| matches!(&e.body, EventBody::Notice { message, .. } if message.contains("not found")));
    assert!(warned, "{events:#?}");
}

#[test]
fn a_conversation_the_hub_did_not_know_had_opened_is_continued() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    drop(client);
    daemon.kill_hub();
    // As if a launch saved the conversation, then crashed before the hub heard about it.
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join(session.id.as_str()), "say:from before the crash\n").unwrap();

    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "recall", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 1);
    assert!(assistant_text(&events).contains("from before the crash"), "{events:#?}");
}
