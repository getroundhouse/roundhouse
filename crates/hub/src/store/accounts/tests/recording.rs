use protocol::model::Rev;

use super::super::*;
use crate::store::tests::store_with_chat;

pub(super) fn logged_in(email: &str, plan: &str) -> AgentAccount {
    AgentAccount {
        id: Some(format!("claude-{email}").into()),
        logged_in: true,
        model_provider: Some("Anthropic API".to_string()),
        plan: Some(plan.to_string()),
        login: Some("Claude account".to_string()),
        email: Some(email.to_string()),
    }
}

pub(super) fn named(store: &Store) -> Option<AccountId> {
    crate::store::tests::control_state(store, &"s".into()).agent.account.id
}

/// The record says nothing of who the account is, which is an observation.
#[test]
fn a_launch_names_its_account_on_the_chat_and_makes_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.chat(&"s".into()).unwrap().rev;

    let launched = store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();

    let account = launched.account.expect("a new record");
    assert_eq!(account.id.as_str(), "claude-ada@example.com");
    assert!(launched.chat);
    assert_eq!(named(&store), Some(account.id.clone()));
    assert!(store.chat(&"s".into()).unwrap().rev > before, "naming an account changes the chat");
}

#[test]
fn a_launch_under_the_same_account_as_before_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    let rev = store.list_records().unwrap().rev;

    let launched = store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();

    assert_eq!(launched, Launched::default());
    assert_eq!(store.list_records().unwrap().rev, rev);
}

#[test]
fn nobody_logged_in_leaves_the_chat_naming_no_account() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    let nobody = AgentAccount { id: None, logged_in: false, ..AgentAccount::default() };

    let launched = store.launched_under(&"s".into(), &nobody).unwrap();

    assert_eq!((launched.account, launched.chat), (None, true));
    assert_eq!(named(&store), None);
    assert_eq!(store.list_records().unwrap().accounts.len(), 1, "the account's record stays");
}

#[test]
fn every_account_is_listed_with_every_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.launched_under(&"s".into(), &logged_in("ada@example.com", "Max")).unwrap();
    store.account_made(&"grace".into()).unwrap();

    let records = store.list_records().unwrap();

    let listed: Vec<&str> = records.accounts.iter().map(|account| account.id.as_str()).collect();
    assert_eq!(listed, ["claude-ada@example.com", "grace"]);
    assert!(records.accounts.iter().all(|account| account.rev > Rev::default() && account.rev <= records.rev));
}
