//! The pass that reads the index ahead of the searches, taken a step at a time where the order matters.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use protocol::client::log::TranscriptScope;
use protocol::client::transcripts::{SEARCH_TIMEOUT, Search, SearchOutcome};
use protocol::fixtures;
use protocol::fixtures::events::user_prompt;
use protocol::model::WorkspaceStatus;

use crate::clock::Clock;
use crate::store::schema::Database;
use crate::store::search::loading::{BATCH, messages};
use crate::store::search::warming::Pass;
use crate::store::tests::{idle_session, store_with_session, workspace_w};
use crate::store::{OneValue, Store, StoreError, WorkspacePlacement, lock, migrated_for_memory};

fn count(store: &Store, query: &str) -> Vec<(String, u64)> {
    let search = Search { query: query.into(), scope: TranscriptScope::default() };
    let found = store.search_groups(&search, Instant::now() + SEARCH_TIMEOUT, 4096).unwrap();
    let SearchOutcome::Found { groups, .. } = found else { panic!("{found:?}") };
    groups.into_iter().map(|group| (group.workspace.to_string(), group.count)).collect()
}

/// The chat `s` says "alder notes", then the chat `closed` of the archived workspace `old` says "birch secret" twice,
/// in the index's last rows.
fn with_an_archive(store: &Store) {
    let mut old = fixtures::workspace("old");
    old.status = WorkspaceStatus::Archived;
    old.archived_at_ms = Some(4);
    store.insert_workspace(&old, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    let mut chat = idle_session(1);
    chat.session.id = "closed".into();
    chat.session.workspace_id = old.id;
    chat.agent_session_id = Some("closed".into());
    store.insert_session(&chat, None).unwrap();
    store.seed_events(&"s".into(), &[(1, user_prompt("alder notes"))]).unwrap();
    store.seed_events(&"closed".into(), &vec![(2, user_prompt("birch secret")); 2]).unwrap();
}

/// Deletes `old` and records "cedar plans" in `s`, which takes one of the rows the deletion freed.
fn delete_and_reuse(store: &Store) {
    let last_row = || -> i64 {
        lock(&store.reader).query_row("SELECT max(id) FROM transcript_messages", [], OneValue::read).unwrap()
    };
    let before = last_row();
    let old = store.get_workspace(&"old".into()).unwrap();
    store.delete_archive(&old.id, old.rev).unwrap();
    store.seed_events(&"s".into(), &[(5, user_prompt("cedar plans"))]).unwrap();
    assert_eq!(last_row(), before - 1);
}

#[test]
fn a_message_in_a_deleted_one_s_row_is_found_by_its_own_words_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    with_an_archive(&store);
    store.warm_search(&|| true).unwrap();
    assert_eq!(store.search_unread(), 0);
    assert_eq!(count(&store, "birch"), [("old".to_owned(), 2)]);
    let emptied = store.search_emptied();

    delete_and_reuse(&store);

    assert!(emptied.has_changed().unwrap());
    // By the index, by every message, and by its workspace.
    assert_eq!(count(&store, "cedar"), [("w".to_owned(), 1)]);
    assert_eq!(count(&store, "ce"), [("w".to_owned(), 1)]);
    assert_eq!(count(&store, "bi"), []);
    assert_eq!(count(&store, "alder"), [("w".to_owned(), 1)]);
}

#[test]
fn a_search_waits_for_a_deletion_under_way_rather_than_read_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    with_an_archive(&store);
    let old = store.get_workspace(&"old".into()).unwrap();
    std::thread::scope(|threads| {
        let writes = store.holding_writes();
        let deleting = threads.spawn(|| store.delete_archive(&old.id, old.rev).map(|_| ()));
        let held = || store.finder.is_locked();
        waiting::thread::until(Duration::from_secs(10), "the deletion never held searches off", held);
        let search = Search { query: "birch".into(), scope: TranscriptScope::default() };
        let soon = Instant::now() + Duration::from_millis(50);
        assert!(matches!(store.search_groups(&search, soon, 4096), Err(StoreError::SearchLimit)));
        drop(writes);
        deleting.join().unwrap().unwrap();
    });
    assert_eq!(count(&store, "birch"), []);
}

#[test]
fn a_batch_read_before_a_deletion_is_thrown_away_and_its_pass_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    with_an_archive(&store);
    let wanted = || true;
    let pass = Pass::new(&store, &wanted);
    let conn = store.database.read_only().unwrap();
    let ids = pass.claim(&conn).unwrap().unwrap();
    let rows = messages(&conn, &ids).unwrap();
    assert_eq!(rows.len(), 3);

    delete_and_reuse(&store);

    assert!(!pass.merge(&rows));
    assert_eq!(store.search_unread(), 2);
    assert!(pass.claim(&conn).unwrap().is_none());
    assert_eq!(count(&store, "ce"), [("w".to_owned(), 1)]);

    // The pass the deletion asks for reads what's there now.
    store.seed_events(&"s".into(), &[(6, user_prompt("dogwood"))]).unwrap();
    store.warm_search(&wanted).unwrap();
    assert_eq!(store.search_unread(), 0);
    assert_eq!(count(&store, "ce"), [("w".to_owned(), 1)]);
}

#[test]
fn two_readers_take_different_rows_and_a_search_meanwhile_reads_them_itself() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let said = 2 * BATCH + 7;
    store.seed_events(&"s".into(), &vec![(1, user_prompt("the sidebar")); said]).unwrap();
    let wanted = || true;
    let pass = Pass::new(&store, &wanted);
    let readers = [(); 2].map(|()| store.database.read_only().unwrap());
    let first = pass.claim(&readers[0]).unwrap().unwrap();
    let second = pass.claim(&readers[1]).unwrap().unwrap();
    assert_eq!((first.len(), second.len()), (BATCH, BATCH));
    assert!(first.iter().all(|id| !second.contains(id)));
    let read = messages(&readers[0], &first).unwrap();

    let all = [("w".to_owned(), said as u64)];
    assert_eq!(count(&store, "sidebar"), all);
    assert_eq!(store.search_unread(), 0);

    // What the pass read meanwhile is already kept, and the rest it has no need to read.
    assert!(pass.merge(&read));
    assert_eq!(pass.claim(&readers[1]).unwrap(), Some(Vec::new()));
    assert_eq!(pass.claim(&readers[0]).unwrap(), None);
    assert_eq!(count(&store, "sidebar"), all);
    assert_eq!(count(&store, "si"), all);
}

#[test]
fn a_pass_reads_no_more_once_it_isn_t_wanted_and_one_that_fails_leaves_searches_working() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_session(dir.path());
    store.seed_events(&"s".into(), &vec![(1, user_prompt("the sidebar")); 3 * BATCH]).unwrap();

    let asked = AtomicUsize::new(0);
    store.warm_search(&|| asked.fetch_add(1, Ordering::Relaxed) == 0).unwrap();
    assert_eq!(store.search_unread(), 2 * BATCH);

    store.database = Database::File(dir.path().join("nothing-here.db"));
    assert!(store.warm_search(&|| true).is_err());
    assert_eq!(store.search_unread(), 2 * BATCH);
    assert_eq!(count(&store, "sidebar"), [("w".to_owned(), 3 * BATCH as u64)]);
}

#[test]
fn a_store_in_memory_is_read_ahead_like_one_in_a_file() {
    let store = Store::in_memory(Clock::fixed(1), migrated_for_memory()).unwrap();
    store.add_project(&"r".into(), &"repo-r".into(), "repo", "/repo", 1).unwrap();
    store.insert_workspace(&workspace_w(1), &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    store.insert_session(&idle_session(1), None).unwrap();
    store.seed_events(&"s".into(), &vec![(1, user_prompt("the sidebar")); BATCH + 1]).unwrap();

    store.warm_search(&|| true).unwrap();

    assert_eq!(store.search_unread(), 0);
    assert_eq!(count(&store, "sidebar"), [("w".to_owned(), BATCH as u64 + 1)]);
}
