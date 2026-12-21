use std::sync::Arc;
use std::time::Instant;

use protocol::client::reader::{Document, Matches};
use protocol::fixtures::events::{text, user_prompt, within};
use protocol::model::Seq;

use super::tests::{notice, store_with_session};
use super::{ReaderError, Scan, Store, lock};

pub(super) fn page(store: &Store, child: Option<&str>, query: &str) -> Result<Matches, ReaderError> {
    let doc = Document { chat: "s".into(), child: child.map(Into::into) };
    let until = Arc::new(Instant::now() + waiting::LIMIT);
    store.find_transcript(&doc, query, &Scan::new(&until), 64 << 10)
}

fn hits(store: &Store, child: Option<&str>, query: &str) -> (Vec<u64>, Seq) {
    let Matches::Found { hits, through } = page(store, child, query).unwrap() else { panic!() };
    (hits.iter().map(|item| item.order.id.seq.get()).collect(), through)
}

#[test]
fn each_document_searches_its_own_items_through_the_chat_save_sequence() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    assert_eq!(hits(&store, None, "train"), (vec![], Seq::default()));
    let append = |body| store.append(&"s".into(), None, &body, None, None, None).unwrap();
    append(user_prompt("Make the train slow down"));
    append(within("call", text("one", "the train's timetable")));
    append(protocol::fixtures::events::taken(Seq::FIRST));
    append(notice("the TRAIN is late"));
    append(within("call", text("two", "nothing here")));
    append(notice("nothing here"));

    assert_eq!(hits(&store, None, "train"), (vec![1, 4], Seq::new(6)));
    assert_eq!(hits(&store, Some("call"), "train"), (vec![2], Seq::new(6)));
}

#[test]
fn a_chat_is_looked_through_on_a_separate_connection() {
    let dir = tempfile::tempdir().unwrap();
    let store = std::sync::Arc::new(store_with_session(dir.path()));
    store.append(&"s".into(), None, &user_prompt("the train"), None, None, None).unwrap();
    // As a long read would.
    let reading = lock(&store.reader);

    let finding = std::thread::spawn({
        let store = store.clone();
        move || hits(&store, None, "train").0
    });

    waiting::thread::wait("Find to finish while another reader is busy", || finding.is_finished());
    drop(reading);
    assert_eq!(finding.join().unwrap(), [1]);
}

#[test]
fn text_written_another_way_in_json_is_still_found() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.append(&"s".into(), None, &user_prompt("say \"slow\"\nthen stop"), None, None, None).unwrap();

    let found = |query| hits(&store, None, query).0;

    assert_eq!(found("\"slow\""), [1], "a quote, which JSON writes with a backslash");
    let only_in_json = "\":\"say";
    assert!(serde_json::to_string(&user_prompt("say")).unwrap().contains(only_in_json));
    assert!(found(only_in_json).is_empty(), "and nothing that's only in how JSON writes it");
}
