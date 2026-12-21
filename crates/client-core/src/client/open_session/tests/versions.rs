use protocol::model::QueuedPrompt;
use protocol::prompt::{Prompt, PromptFrom};

use super::super::View;
use super::session;
use super::views::server;
use crate::Hub;

#[test]
fn a_version_stays_as_it_was_while_the_log_goes_on() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&session(), View::Own);
    let before = open.version();

    open.add_pending(QueuedPrompt {
        intent: None,
        client_msg_id: "m1".into(),
        prompt: Prompt::new("next"),
        from: PromptFrom::Person,
        compaction: None,
    });

    assert!(before.pending().is_empty(), "the version read before stays as it was");
    assert_eq!(open.version().pending().len(), 1, "and the next has it");
    assert_eq!(open.read(|log| log.pending().len()), 1, "as reading the log now does");
}

#[test]
fn a_session_thats_been_deleted_is_let_go_of_rather_than_reported() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let mut deleted = session();
    deleted.id = "deleted".into();
    let open = hub.open_transcript(&deleted, View::Subagent("child".into()));
    open.follow.changed.recv_timeout(waiting::LIMIT).expect("never heard back");
    waiting::thread::wait("the deleted session was let go", || !open.follow.connected());
    assert!(open.take_errors().is_empty());
}
