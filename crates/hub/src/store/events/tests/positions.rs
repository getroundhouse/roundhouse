use std::sync::Arc;

use diagnostics::Entry;
use protocol::capability::account::CredentialRequests;
use protocol::capability::{Capabilities, Claimed};
use protocol::client::reader::{Delivery, Document, Unconfirmed};
use protocol::client::window::{Filter, INITIAL_ITEMS, Window};
use protocol::event::EventBody;
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::fixtures;
use protocol::fixtures::events::{taken, text, user_prompt};
use protocol::model::Seq;

use super::links::{append, verify_replay};
use crate::store::OneValue;
use crate::store::tests::store_with_session;

#[test]
fn settlements_move_only_prompts_and_replay_keeps_the_same_order_and_identity() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let order = || {
        store
            .reader
            .lock()
            .prepare("SELECT seq FROM transcript_items ORDER BY position,seq,member")
            .unwrap()
            .query_map([], OneValue::read::<u64>)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    for body in [
        text("a", "start"),
        taken(Seq::FIRST),
        user_prompt("first"),
        user_prompt("skipped"),
        user_prompt("last"),
        text("b", "working"),
    ] {
        append(&store, &body, 1);
    }
    assert_eq!(order(), [1, 2, 6, 3, 4, 5], "every prompt waits after what's recorded");
    append(&store, &taken(Seq::new(3)), 1);
    assert_eq!(order(), [1, 2, 6, 3, 7, 4, 5]);
    append(&store, &EventBody::PromptDropped { prompt: Seq::new(5) }, 1);
    assert_eq!(order(), [1, 2, 6, 3, 7, 5, 8, 4], "the skipped one still waits");
    append(&store, &user_prompt("waiting"), 1);
    append(&store, &text("c", "more"), 1);
    assert_eq!(order(), [1, 2, 6, 3, 7, 5, 8, 10, 4, 9]);
    verify_replay(&store);
}

#[test]
fn a_prompt_nobody_answered_for_stays_where_it_was_sent_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    for body in [
        user_prompt("first"),
        taken(Seq::FIRST),
        user_prompt("unanswered"),
        text("a", "working"),
        EventBody::PromptUnconfirmed { prompt: Seq::new(3), withdrawn: true },
        text("b", "more"),
    ] {
        append(&store, &body, 1);
    }

    let doc = Document { chat: "s".into(), child: None };
    let items = store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap().items;

    let shown: Vec<_> = items.iter().map(|item| (item.order.id.seq.get(), item.unconfirmed)).collect();
    assert_eq!(shown, [(1, None), (3, Some(Unconfirmed { withdrawn: true })), (4, None), (6, None)]);
    verify_replay(&store);
}

#[test]
fn diagnostics_keeps_the_recording_history_when_the_conversation_moves_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let doc = Document { chat: "s".into(), child: None };
    let mut claims = Capabilities::default();
    claims.account.credential_requests = Some(CredentialRequests::default());
    claims.account.credential_delivery = Some(Claimed {});
    let mut started = fixtures::started_claiming(claims);
    let EventBody::AgentStarted { login, .. } = &mut started else { unreachable!() };
    *login = Some(SuppliedLogin { source: LoginSource::HubChatgpt, expires_at_ms: Some(10) });
    for body in [
        started,
        user_prompt("first"),
        taken(Seq::new(2)),
        user_prompt("second"),
        EventBody::PromptDropped { prompt: Seq::new(4) },
        fixtures::request_failed("limited", None),
    ] {
        append(&store, &body, 1);
    }
    let read = |filter| {
        let window = Window::Latest { count: INITIAL_ITEMS, filter };
        store.subscription_batch(&doc, window, Seq::default(), None).unwrap().items
    };
    let conversation = read(Filter::Conversation);
    assert_eq!(conversation.iter().map(|i| i.order.id.seq.get()).collect::<Vec<_>>(), [1, 2, 4, 6]);
    assert_eq!(conversation[1].delivery, Delivery::Taken(Seq::new(3)));
    assert_eq!(conversation[2].delivery, Delivery::Dropped(Seq::new(5)));
    let all = read(Filter::Diagnostics);
    assert_eq!(all.iter().map(|i| i.place.get()).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(all[1].order.position, all[2].order.position);
    assert_eq!(all[3].order.position, all[4].order.position);
    let failed = Entry::from_items(&doc, &[Arc::new(all[5].clone())]).unwrap();
    assert_eq!(failed.derived.unwrap().last_supply_seq, Seq::FIRST);
    let alone = Window::Latest { count: 1, filter: Filter::Diagnostics };
    let alone = store.subscription_batch(&doc, alone, Seq::default(), None).unwrap().items;
    assert_eq!(alone, all[5..], "it says the same however little of the run is loaded");
    assert_eq!(conversation[3].login, None, "only diagnostics show it");
}
