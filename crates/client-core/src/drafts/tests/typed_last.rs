use std::time::{SystemTime, UNIX_EPOCH};

use protocol::client::chat_drafts;
use protocol::client::chats::ChatRefusal;

use super::*;
use crate::client::queries::control_pipe;

fn now_ms() -> i64 {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

/// Keeps each chat's draft at revision 5, and sends on each change's `typed_at_ms`.
fn stamping_hub() -> (Connection, flume::Receiver<i64>) {
    let (said, heard) = flume::unbounded();
    let (client, _) = control_pipe("writer");
    keeping::attach(&client, move |request| {
        let (id, _, draft, typed_at_ms): keeping::Composer = rrpc::decode(&request.input)?;
        let _ = said.send(typed_at_ms);
        let draft = Draft { text: draft.text, ..Default::default() };
        rrpc::encode(Ok::<_, ChatRefusal>(chat_drafts::KeptDraft { id, rev: Rev::new(5), draft }))
    });
    (client, heard)
}

#[test]
fn a_change_says_it_was_typed_as_it_was_handed_over_rather_than_as_it_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = hub(&dir.path().join("gone.sock"), Answer::HangsUp);
    let drafts = Drafts::start(&gone);
    let before = now_ms();
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed with no hub")));
    let typed = now_ms();
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    waiting::thread::wait("the clock to pass when it was typed", || now_ms() > typed);
    let (client, stamps) = stamping_hub();

    drafts.reconnect(&client);

    let stamp = stamps.recv_timeout(waiting::LIMIT).unwrap();
    assert!((before..=typed).contains(&stamp), "typed between {before} and {typed}, and it says {stamp}");
}

/// The hub's draft is the one this client last had, so only the refusal says to show it.
#[test]
fn a_change_refused_for_one_typed_after_it_leaves_the_hubs_draft_though_this_client_had_it_already() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub(&dir.path().join("hub.sock"), Answer::TypedLaterElsewhere);
    let drafts = Drafts::start(&client);
    let hubs = told("a", 3, "typed before");
    assert_eq!(drafts.take_composer(&hubs).text, "typed before");

    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed on the train")));

    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.unkept(&DraftKey::Composer(chat("a"))), "the hub answered, so nothing's on its way");
    assert!(drafts.from_elsewhere(&KeptDraft::composer(&hubs)), "the hub's draft shows, though it's what was agreed");
    assert_eq!(drafts.take_composer(&hubs).text, "typed before");
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&hubs)), "and once it's taken, it's this client's again");
}

#[test]
fn a_change_from_here_kept_after_one_refused_is_this_clients_again() {
    let dir = tempfile::tempdir().unwrap();
    let (refusing, _) = hub(&dir.path().join("refusing.sock"), Answer::TypedLaterElsewhere);
    let drafts = Drafts::start(&refusing);
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed on the train")));
    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    drafts.reconnect(&keeping_hub(&dir.path().join("hub.sock"), 5));

    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed after")));

    drafts.caught_up().recv_timeout(waiting::LIMIT).unwrap();
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&told("a", 5, "typed after"))), "the record it was kept in");
    assert!(!drafts.from_elsewhere(&KeptDraft::composer(&told("a", 4, "typed elsewhere"))), "nor an older one");
}
