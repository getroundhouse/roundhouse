#![cfg(test)]

use protocol::event::{ChatEvent, EventBody, NoticeLevel};
use protocol::model::{AgentConversationId, ChatId};

use crate::support::{TestDaemon, assistant_text};

fn conversation(daemon: &TestDaemon, chat: &ChatId) -> AgentConversationId {
    hub::store::Store::recorded_conversation(&daemon.paths().database, chat).unwrap().unwrap()
}

#[test]
fn a_deleted_conversation_recovers_recent_history_once_with_a_warning() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let first = crate::support::prompt_and_wait(&client, &chat.id, "say:first");
    drop(client);
    daemon.stop_hub();
    // The hub thinks this conversation exists, because it saw it open.
    std::fs::remove_file(daemon.agent_state().join(conversation(&daemon, &chat.id).as_str())).unwrap();

    daemon.start_hub();
    let client = daemon.client();
    client.chat_prompt(&chat.id, "say:second", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert!(assistant_text(&events).ends_with("second"));
    let warnings = |events: &[ChatEvent]| {
        events
            .iter()
            .filter(|e| {
                let EventBody::Notice { level: NoticeLevel::Warning, message, .. } = &e.body else { return false };
                message.contains("with recent chat history")
            })
            .count()
    };
    assert_eq!(warnings(&events), 1, "{events:#?}");

    drop(client);
    daemon.stop_hub();
    daemon.start_hub();
    let client = daemon.client();
    client.chat_prompt(&chat.id, "recall", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 3);
    let recalled = format!("I have seen: [prompt {}] | say:first | say:second | recall", first.get());
    assert!(assistant_text(&events).ends_with(&recalled), "{events:#?}");
    assert_eq!(warnings(&events), 1, "the replacement resumed normally");
}

#[test]
fn a_conversation_the_hub_did_not_know_had_opened_is_continued() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    drop(client);
    daemon.kill_hub();
    let saved = conversation(&daemon, &chat.id);
    assert_ne!(saved.as_str(), chat.id.as_str());
    // As if a launch saved the conversation, then crashed before the hub heard about it.
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join(saved.as_str()), "say:from before the crash\n").unwrap();

    daemon.start_hub();
    let client = daemon.client();
    client.chat_prompt(&chat.id, "recall", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    assert!(assistant_text(&events).contains("from before the crash"), "{events:#?}");
    assert_eq!(conversation(&daemon, &chat.id), saved);
}
