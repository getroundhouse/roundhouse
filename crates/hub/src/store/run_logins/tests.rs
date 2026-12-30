use std::path::Path;

use protocol::model::{AccountSource, AgentAccount, AgentKind};

use super::*;
use crate::login_files::LoginFile;
use crate::store::tests::{control_state, new_chat, person_sends, store_with_chat};
use crate::store::{ByColumn, ChatLogin, Columns, Connecting, Creation, Placed, columns};

fn started(store: &Store, run: u64) {
    store.transaction(|tx| file_run_login(tx, &"s".into(), RunId::new(run))).unwrap();
}

columns! {
    struct RunColumns { session_id, run, account_id }
}

fn runs_given_logins(store: &Store) -> Vec<(String, u64, String)> {
    let conn = lock(&store.reader);
    let sql = format!("SELECT {} FROM runs_under_logins ORDER BY session_id, run", RunColumns::LIST);
    let mut statement = conn.prepare(&sql).unwrap();
    let c = RunColumns::at(0);
    let rows = statement
        .query_map([], |row| Ok((row.at(c.session_id)?, row.at::<i64>(c.run)?.cast_unsigned(), row.at(c.account_id)?)))
        .unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

fn connecting<'a>(account: &'a AccountId, name: &'a str, file: &'a LoginFile) -> Connecting<'a> {
    Connecting {
        account,
        agent: AgentKind::Claude,
        name,
        file,
        connected_at_ms: 100,
        ends_at_ms: None,
        registration: None,
    }
}

fn store_with_a_login(dir: &Path) -> Store {
    let store = store_with_chat(dir);
    let file = LoginFile::new();
    store.connect_login(&connecting(&"given".into(), "Work", &file)).unwrap();
    store
}

/// A chat on none can name an account, as one from before chats were put on accounts can. A chat on the hub's login
/// goes on naming the account it's on.
#[test]
fn a_run_given_no_login_stops_a_chat_on_none_naming_a_held_logins_account_but_not_a_chat_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let s = ChatId::from("s");
    lock(&store.writer).execute("UPDATE chat_execution SET account_id = 'given' WHERE chat_id = 's'", []).unwrap();

    started(&store, 1);
    let named_on_none = control_state(&store, &"s".into()).agent.account.id;
    store.record_run_login(&s, RunId::new(2), &"given".into(), Placed::ByDefault).unwrap();
    started(&store, 2);
    let given = store.run_login(&s, RunId::new(2)).unwrap();
    started(&store, 3);

    assert_eq!((named_on_none, given), (None, Some("given".into())));
    assert_eq!(control_state(&store, &"s".into()).agent.account.id, Some("given".into()));
}

#[test]
fn a_launch_given_a_login_after_the_person_sent_its_agent_something_is_when_the_logins_account_was_last_used() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let s = ChatId::from("s");
    let (sent, _) = person_sends(&store);

    let recorded = store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();

    assert_eq!(recorded.and_then(|account| account.used_at_ms), Some(sent));
}

#[test]
fn a_run_given_a_login_its_account_was_used_after_in_another_chat_leaves_that_later_use() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let s = ChatId::from("s");
    person_sends(&store);
    lock(&store.writer).execute("UPDATE accounts SET used_at_ms = ?", [i64::MAX]).unwrap();

    let recorded = store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();

    assert_eq!(recorded, None);
    assert_eq!(store.account(&"given".into()).unwrap().unwrap().used_at_ms, Some(i64::MAX));
}

#[test]
fn a_run_given_no_login_leaves_the_chat_naming_the_account_its_worker_said() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let worker_said =
        AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..Default::default() };
    store.launched_under(&"s".into(), &worker_said).unwrap();

    started(&store, 1);

    assert_eq!(control_state(&store, &"s".into()).agent.account.id, worker_said.id);
}

#[test]
fn once_a_run_has_started_the_logins_the_chats_other_runs_were_given_are_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    store.create_chat(&new_chat("t", "w"), Creation::Seed).unwrap().unwrap();
    for run in 1..=3 {
        store.record_run_login(&"s".into(), RunId::new(run), &"given".into(), Placed::ByDefault).unwrap();
    }
    store.record_run_login(&"t".into(), RunId::new(4), &"given".into(), Placed::ByDefault).unwrap();

    started(&store, 2);

    let given = |chat: &str, run| (chat.to_string(), run, "given".to_string());
    assert_eq!(runs_given_logins(&store), [given("s", 2), given("t", 4)], "another chat's runs keep their logins");
}

#[test]
fn the_logins_a_chats_runs_were_given_go_with_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    store.record_run_login(&"s".into(), RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();

    let deleted = store.delete_unused_chat(&"s".into()).unwrap();

    assert!(deleted.is_some());
    assert_eq!(runs_given_logins(&store), []);
}

#[test]
fn a_chats_first_launch_under_a_held_login_puts_it_on_the_hubs_for_that_account_and_a_later_one_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let file = LoginFile::new();
    store.connect_login(&connecting(&"other".into(), "Personal", &file)).unwrap();
    let s = ChatId::from("s");
    let before = store.chat(&s).unwrap().rev;
    let initial = control_state(&store, &s).agent.account;
    assert_eq!((initial.source, initial.id), (None, None));

    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();
    let after = store.chat(&s).unwrap().rev;
    let later = store.record_run_login(&s, RunId::new(2), &"other".into(), Placed::ByDefault).unwrap();

    assert_eq!(store.chat_login(&s).unwrap().1, ChatLogin::Hub("given".into()));
    assert!(after > before);
    assert_eq!(later, None);
    assert_eq!(store.chat(&s).unwrap().rev, after, "nothing about it changed");
}

/// A run filed under another login can be the chat's agent from before a move, still running.
#[test]
fn filing_a_run_under_another_login_leaves_a_chat_on_the_hubs_on_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let file = LoginFile::new();
    store.connect_login(&connecting(&"other".into(), "Personal", &file)).unwrap();
    let s = ChatId::from("s");
    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();
    store.record_run_login(&s, RunId::new(2), &"other".into(), Placed::ByDefault).unwrap();
    let before = store.chat(&s).unwrap().rev;
    let ambient = AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..Default::default() };

    started(&store, 2);
    let worker_said = store.launched_under(&s, &ambient).unwrap();
    let worker_couldnt_tell = store.launched_under(&s, &AgentAccount::default()).unwrap();

    assert!(!worker_said.chat && !worker_couldnt_tell.chat);
    assert_eq!(store.chat_login(&s).unwrap().1, ChatLogin::Hub("given".into()));
    assert_eq!(store.chat(&s).unwrap().rev, before);
}

/// One whose worker can't say, as with nobody logged in, is left on none, so its next launch given a login puts it on
/// the hub's login.
#[test]
fn a_chat_is_put_on_the_ambient_login_once_its_worker_says_whose_it_is_until_its_moved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    store.create_chat(&new_chat("t", "w"), Creation::Seed).unwrap().unwrap();
    let (s, t) = (ChatId::from("s"), ChatId::from("t"));
    let before = store.chat(&s).unwrap().rev;
    let ambient = AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..Default::default() };

    let put = store.launched_under(&s, &ambient).unwrap();
    let after = store.chat(&s).unwrap().rev;
    let reported = control_state(&store, &s).agent.account;
    let again = store.launched_under(&s, &ambient).unwrap();
    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();
    let still = store.chat(&s).unwrap().rev;
    store.assign_chat_account(&s, &"given".into()).unwrap();
    let moved = store.chat_login(&s).unwrap().1;
    let nobody = store.launched_under(&t, &AgentAccount::default()).unwrap();
    let unnamed = store.chat_login(&t).unwrap().1;
    store.record_run_login(&t, RunId::new(2), &"given".into(), Placed::ByDefault).unwrap();

    assert!(put.ambient && put.chat && !again.ambient && !again.chat);
    assert_eq!((reported.source, &reported.id), (Some(AccountSource::Ambient), &ambient.id));
    assert!(after > before);
    assert_eq!(still, after, "nothing about it changed");
    assert_eq!(moved, ChatLogin::Hub("given".into()));
    assert!(!nobody.ambient);
    assert_eq!(unnamed, ChatLogin::NoneYet);
    assert_eq!(store.chat_login(&t).unwrap().1, ChatLogin::Hub("given".into()));
}

/// One given none leaves it so, rather than put it on the ambient login, since it was put on the hub's login.
#[test]
fn a_chat_whose_record_says_the_hubs_but_names_no_account_is_put_on_its_next_launchs() {
    let (dir, other_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (store, other) = (store_with_a_login(dir.path()), store_with_chat(other_dir.path()));
    let s = ChatId::from("s");
    for store in [&store, &other] {
        lock(&store.writer)
            .execute("UPDATE chat_execution SET account_source = 'hub' WHERE chat_id = 's'", [])
            .unwrap();
        assert_eq!(store.chat_login(&s).unwrap().1, ChatLogin::NoneYet);
    }

    let ambient = AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..Default::default() };

    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();
    let given_none = other.launched_under(&s, &ambient).unwrap();

    assert_eq!(store.chat_login(&s).unwrap().1, ChatLogin::Hub("given".into()));
    assert!(!given_none.ambient && !given_none.chat);
    assert_eq!(other.chat_login(&s).unwrap().1, ChatLogin::NoneYet);
}

/// A move to where it is changes nothing.
#[test]
fn a_moved_chat_is_on_its_account_and_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let file = LoginFile::new();
    store.connect_login(&connecting(&"other".into(), "Personal", &file)).unwrap();
    let s = ChatId::from("s");
    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::ByDefault).unwrap();
    started(&store, 1);
    let before = store.chat(&s).unwrap().rev;

    store.assign_chat_account(&s, &"given".into()).unwrap();
    let kept = store.chat(&s).unwrap().rev;
    store.assign_chat_account(&s, &"other".into()).unwrap();
    let after = control_state(&store, &s).agent.account;

    assert_eq!(kept, before, "nothing about it changed");
    let other = Some(AccountId::from("other"));
    assert_eq!((after.source, after.id), (Some(AccountSource::Hub), other));
}

/// A later launch leaves the chat saying Automatic put it on its account.
#[test]
fn a_chat_automatic_put_on_an_account_says_so_until_its_moved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let s = ChatId::from("s");
    let placed = |store: &Store| control_state(store, &s).agent.account.placed_automatically;

    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::Automatically).unwrap();
    let after_first = placed(&store);
    store.record_run_login(&s, RunId::new(2), &"given".into(), Placed::ByDefault).unwrap();
    let after_later = placed(&store);
    store.assign_chat_account(&s, &"given".into()).unwrap();

    assert!(after_first);
    assert!(after_later, "a later launch leaves it");
    assert!(!placed(&store), "a move ends it");
}

/// Only a chat on none is marked as needing one.
#[test]
fn a_chat_that_needed_an_account_doesnt_once_a_launch_is_given_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_a_login(dir.path());
    let s = ChatId::from("s");
    let needs = |store: &Store| control_state(store, &s).agent.account.needs_an_account;

    let marks = |store: &Store| store.transaction(|tx| needs_an_account(tx, &s)).unwrap();
    let marked = marks(&store);
    let after_marking = needs(&store);
    store.record_run_login(&s, RunId::new(1), &"given".into(), Placed::Automatically).unwrap();
    let on_an_account = marks(&store);

    assert!(marked && after_marking);
    assert!(!needs(&store), "a launch given a login puts it on an account");
    assert!(!on_an_account && !needs(&store), "a chat on an account doesn't need one");
}
