use protocol::model::AccountSource;
use protocol::worker::AccountFor;
use test_worker::WorkerAnswer;

use super::two_accounts::{Chats, cold};
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, logged_in, logged_in_as};

/// A new chat on the same machine goes on the hub's login, since the hub's default wins over the machine's login. Once
/// moved, its first request isn't taken for one that found the cache expired, since the ambient account's cache is
/// another.
#[tokio::test]
async fn a_chat_on_the_ambient_login_stays_on_it_once_a_login_is_added_until_its_moved() {
    let dir = tempfile::tempdir().unwrap();
    let chats = Chats::new(dir.path());
    let (workspace, chat) = a_chat(&chats.hub).await;
    logged_in(&chats.asked, &workspace.id, |_| Ok(logged_in_as("ada@example.com", "Max")));
    let first = chats.token_in_turn(&chat.id, Some(cold())).await;
    // Only the worker says whose an ambient login is, so the chat names it a moment after its agent launches.
    let named = || chats.record(&chat.id).account.is_some();
    waiting::task::until(TIMEOUT, "the chat to name the ambient login's account", named).await;
    let ambient = chats.record(&chat.id);

    let work = chats.connect("Work").await;
    chats.crash(&chat.id).await;
    let still_ambient = chats.token_in_turn(&chat.id, None).await;
    let new_chat = chats.another_chat(&workspace).await;
    let under_the_default = chats.token_in_turn(&new_chat, None).await;
    chats.assign(&chat.id, &work.id, false).await.unwrap();
    let under_work = chats.token_in_turn(&chat.id, Some(cold())).await;

    assert_eq!(first, None, "it was handed no login");
    assert_eq!((ambient.account_source, ambient.hub_account()), (Some(AccountSource::Ambient), None));
    assert_eq!(still_ambient, None, "it was handed no login");
    assert_eq!(chats.launches(&chat.id), [false, true, true], "launched again, and again once it was moved");
    assert_eq!(under_the_default.as_deref(), Some("work-token"));
    assert_eq!(chats.on(&new_chat), Some(work.id.clone()), "the new chat is on the default, not the machine's login");
    assert_eq!(under_work.as_deref(), Some("work-token"));
    assert_eq!(chats.on(&chat.id), Some(work.id));
    assert_eq!(chats.found_expired(&chat.id), []);
}

/// It isn't put on the ambient login, since there's no account to show it under. Its first request under the login
/// isn't taken for one that found the cache expired, since the record named no account.
#[tokio::test]
async fn a_chat_whose_first_launch_found_nobody_logged_in_is_put_on_the_default_once_one_is_added() {
    let dir = tempfile::tempdir().unwrap();
    let chats = Chats::new(dir.path());
    let (_, chat) = a_chat(&chats.hub).await;
    let first = chats.token_in_turn(&chat.id, Some(cold())).await;
    // The worker is asked whose the machine's login is as the agent starts. Its answer changes nothing on the chat's
    // record, so there's nothing later to wait for: the hub files it as soon as it comes, long before the launch below.
    let asked_whose = || !chats.asked.requests::<AccountFor>().is_empty();
    waiting::task::until(TIMEOUT, "the worker to be asked whose the machine's login is", asked_whose).await;
    let nobody = chats.record(&chat.id);
    let cached = chats.cache_held(&chat.id);

    let work = chats.connect("Work").await;
    chats.crash(&chat.id).await;
    let under_work = chats.token_in_turn(&chat.id, Some(cold())).await;

    assert_eq!(first, None, "it was handed no login");
    assert_eq!((nobody.account_source, nobody.account), (None, None));
    assert!(cached.is_some(), "its first turn left something cached");
    assert_eq!(under_work.as_deref(), Some("work-token"));
    assert_eq!(chats.on(&chat.id), Some(work.id));
    assert_eq!(chats.found_expired(&chat.id), []);
}

/// The worker can say whose the login is after the first turn has ended, and it was that login's all along.
#[tokio::test]
async fn a_chat_that_learns_whose_its_machines_login_is_keeps_what_its_first_turn_left_cached() {
    let dir = tempfile::tempdir().unwrap();
    let chats = Chats::new(dir.path());
    let (workspace, chat) = a_chat(&chats.hub).await;
    let (says, said) = tokio::sync::oneshot::channel();
    let said = parking_lot::Mutex::new(Some(said));
    chats.asked.worker(&workspace.id).on(move |_: &AccountFor| Some(WorkerAnswer::Later(said.lock().take()?)));
    chats.token_in_turn(&chat.id, Some(cold())).await;
    let (unnamed, left) = (chats.record(&chat.id).account, chats.cache_held(&chat.id));

    says.send(Ok(logged_in_as("ada@example.com", "Max"))).unwrap();
    let named = || chats.record(&chat.id).account.is_some();
    waiting::task::until(TIMEOUT, "the chat to name the machine's login's account", named).await;
    chats.token_in_turn(&chat.id, None).await;

    assert_eq!(unnamed, None, "its first turn ended before the worker said");
    assert!(left.is_some(), "its first turn left something cached");
    assert_eq!(chats.cache_held(&chat.id), left);
}
