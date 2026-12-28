use super::*;

fn used_at(store: &Store, account: &str) -> Option<i64> {
    store.account(&account.into()).unwrap().unwrap().used_at_ms
}

#[test]
fn what_the_person_sends_a_chats_agent_is_when_the_chats_account_was_last_used_and_nothing_else_is() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    let before = store.account(&"claude-ada@example.com".into()).unwrap().unwrap();

    let (sent, told) = person_sends(&store);
    let after_sending = store.account(&"claude-ada@example.com".into()).unwrap().unwrap();
    // Earlier than any clock could say, so what the agent records next can't land on the same moment and go unseen.
    lock(&store.writer).execute("UPDATE accounts SET used_at_ms = 0", []).unwrap();
    let from_the_agent = store.append(&"s".into(), Some(RunId::new(1)), &prompt("from the agent", 0));

    assert_eq!(before.used_at_ms, None, "launching isn't using it");
    assert_eq!(after_sending.used_at_ms, Some(sent));
    assert_eq!(told, Some(after_sending.clone()), "the hub is given the record to announce");
    assert!(after_sending.rev > before.rev, "it's a change to the account's record");
    assert_eq!(used_at(&store, "claude-ada@example.com"), Some(0), "what the agent records isn't use");
    assert_eq!(from_the_agent.unwrap().account, None);
}

#[test]
fn a_chats_account_named_once_the_person_had_sent_its_agent_something_was_used_then() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (sent, _) = person_sends(&store);

    let launched = store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    let again = store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();

    assert_eq!(launched.account.and_then(|account| account.used_at_ms), Some(sent));
    assert_eq!(again, Launched::default(), "filing the same launch again changes nothing");
}

#[test]
fn an_account_used_later_by_another_chat_keeps_that() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    lock(&store.writer).execute("UPDATE accounts SET used_at_ms = ?", [i64::MAX]).unwrap();

    person_sends(&store);

    assert_eq!(used_at(&store, "claude-ada@example.com"), Some(i64::MAX));
}

/// A chat moves when its next launch runs under another login, or the hub starts its agent under one.
#[test]
fn a_chat_that_moves_to_another_account_leaves_what_it_was_sent_with_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    let (sent, _) = person_sends(&store);

    let moved = store.launched_under(&"s".into(), &logged_in("grace@example.com", "Pro")).unwrap();

    assert_eq!(named(&store), Some("claude-grace@example.com".into()));
    assert_eq!(moved.account.map(|account| account.used_at_ms), Some(None), "a new account, not used yet");
    assert_eq!(used_at(&store, "claude-ada@example.com"), Some(sent));
}

/// Another chat uses the account later when it's sent something after this one, whose agent hasn't launched yet.
#[test]
fn a_launch_filed_after_another_chat_used_its_account_leaves_that_later_use() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.account_made(&"claude-ada@example.com".into()).unwrap();
    person_sends(&store);
    lock(&store.writer).execute("UPDATE accounts SET used_at_ms = ?", [i64::MAX]).unwrap();

    let launched = store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();

    assert_eq!(used_at(&store, "claude-ada@example.com"), Some(i64::MAX));
    assert_eq!(launched.account, None, "nothing of its record changed");
}
