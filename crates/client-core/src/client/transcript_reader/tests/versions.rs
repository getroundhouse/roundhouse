use protocol::client::window::{Change, Delta, PromptState, SentPrompt, Waiting, Window};
use protocol::model::{Place, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::View;
use super::views::server;
use crate::Hub;

#[test]
fn a_version_stays_as_it_was_while_the_log_goes_on() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&"s".into(), View::Own);
    let before = open.version();

    open.add_pending(QueuedPrompt {
        client_msg_id: "m1".into(),
        revision: 0,
        prompt: Prompt::new("next"),
        from: PromptFrom::Person,
        compaction: None,
    });

    assert!(before.pending().is_empty(), "the version read before stays as it was");
    assert_eq!(open.version().pending().len(), 1, "and the next has it");
    assert_eq!(open.read(|log| log.pending().len()), 1, "as reading the log now does");
}

#[test]
fn a_handoff_changes_at_the_same_sequence_and_a_reconnect_replaces_it() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let open = hub.open_transcript(&"s".into(), View::Own);
    let stream = peer.follows.recv_timeout(waiting::LIMIT).unwrap();
    stream.replace(Window::LATEST, 0, 20, 10, 20);
    waiting::thread::wait("the window arrived", || open.caught_up());
    open.catch_up();
    let handoff = |generation, state| {
        let sent = vec![SentPrompt { id: "p".into(), logged: Seq::FIRST, state }];
        let delta = Delta {
            through: Seq::new(20),
            window: Window::LATEST,
            change: Change::Covered,
            generation,
            last: Place::new(10),
            earlier: true,
            later: false,
            waiting: Some(Waiting { sent, ..Waiting::default() }),
        };
        stream.updates.send(Ok(rrpc::Delivery::Value(rrpc::encode(delta).unwrap(), 20))).unwrap();
    };
    let shown = || open.read(|log| log.sent_prompts().first().map(|p| p.state));

    handoff(0, PromptState::Sending);
    waiting::thread::wait("the prompt is on its way", || shown() == Some(PromptState::Sending));
    let (sending, changes) = open.catch_up();
    assert!(changes.waiting && changes.rows.is_none());
    handoff(0, PromptState::Uncertain);
    waiting::thread::wait("the worker disconnected", || shown() == Some(PromptState::Uncertain));
    assert_eq!(sending.sent_prompts()[0].state, PromptState::Sending);
    handoff(1, PromptState::Pending);
    stream.updates.send(Ok(rrpc::Delivery::Progress(21))).unwrap();
    waiting::thread::wait("past the wrong generation", || open.version().through() == Seq::new(21));
    assert_eq!(shown(), Some(PromptState::Uncertain));

    let replacement = server(2);
    hub.carry_on_to(&replacement.connection);
    let next = replacement.follows.recv_timeout(waiting::LIMIT).unwrap();
    next.replace(Window::LATEST, 0, 1, 1, 1);
    waiting::thread::wait("the restored window", || open.caught_up() && open.version().row_count() == 1);
    assert_eq!(shown(), None);
}

#[test]
fn a_chat_thats_been_deleted_is_let_go_of_rather_than_reported() {
    let peer = server(1);
    let hub = Hub::caught_up_on(&peer.connection);
    let deleted = "deleted".into();
    let open = hub.open_transcript(&deleted, View::Subagent("child".into()));
    open.follow.changed.recv_timeout(waiting::LIMIT).expect("never heard back");
    waiting::thread::wait("the deleted chat was let go", || !open.follow.connected());
    assert!(open.take_errors().is_empty());
}
