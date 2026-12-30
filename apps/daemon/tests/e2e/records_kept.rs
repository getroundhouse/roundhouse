//! The store's own tests read each part of a record back, so this restarts a hub once, for everything a chat's first
//! turn and the person leave on its record, rather than once for each.

#![cfg(test)]

use client_core::Connection;
use protocol::client::transcripts::TranscriptsClient;
use protocol::event::EventBody;
use protocol::model::{ChatId, Observation, Records, Rev};

use crate::accounts::{limits_of, named_account, wait_for_adas_week};
use crate::carrying_on::update;
use crate::context::{after_prompts, wait_for_context};
use crate::support::{self, TestDaemon, wait_for_pull_request_looked_for, wait_until};

/// The person read the chat and then marked it unread, so it's neither what a reply leaves nor what reading does. The
/// hub that comes back still knows when the request before was sent, so it finds the next one found the cache expired.
#[test]
fn a_chats_record_its_accounts_and_every_other_are_as_they_were_once_the_hub_has_restarted() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    crate::support::prompt_and_wait(&client, &chat.id, "say:hello");
    wait_for_pull_request_looked_for(&client, &workspace.id);
    wait_for_context(&client, &chat.id, &after_prompts(1));
    wait_for_adas_week(&client, &chat.id);
    let replied = test_hub::chat_meta(&client, &chat.id);
    client.chat_mark_read(&chat.id, replied.reading.reply_seq).unwrap();
    client.chat_mark_unread(&chat.id).unwrap();
    let marked = test_hub::chat_meta(&client, &chat.id);
    let before = test_hub::listed_chat(&client, &chat.id);
    let account = named_account(&client, &chat.id).expect("the chat names its account");
    let limits = limits_of(&client, &account.id);
    // Something cached, as the hub says.
    wait_for_something_cached(&client, &chat.id);
    let directory = test_hub::listed_workspaces(&client);
    let all_before = client.records().unwrap();

    update(&mut daemon);
    let client = daemon.client();
    let restored_chat = test_hub::chat_meta(&client, &chat.id);
    let after = test_hub::listed_chat(&client, &chat.id);
    let account_after = named_account(&client, &chat.id);
    let limits_after = limits_of(&client, &account.id);
    let restored = test_hub::listed_workspaces(&client);
    let all_after = client.records().unwrap();
    crate::support::prompt_and_wait(&client, &chat.id, "cold");

    assert!(marked.unread(), "marked unread");
    assert_eq!(restored_chat, marked);
    assert!(!limits.is_empty(), "its limits heard");
    assert_eq!(after, before, "the chat's record, its revision and all");
    assert_eq!(account_after, Some(account), "the account's record, its revision and all");
    assert_eq!(limits_after, limits, "and its limits");
    let [local] = all_after.providers.as_slice() else { panic!("the local provider") };
    assert!(local.rev > all_before.rev, "the new hub published the local provider again");
    assert_eq!(restored.get(&workspace.id).unwrap().rev, directory.get(&workspace.id).unwrap().rev);
    assert_eq!(kept(all_after), kept(all_before), "every record the hub keeps, revisions and all");
    // The hub writes this down apart from the turn, so it can follow the turn's end.
    wait_until("the hub that came back to know when the request before was sent", || {
        let events = daemon.events(&chat.id);
        events.iter().filter(|e| matches!(e.body, EventBody::CacheExpired { .. })).count() == 1
    });
}

fn wait_for_something_cached(client: &Connection, chat: &ChatId) {
    wait_until("the cache to hold the conversation", || {
        let related = client.snapshot(|api: TranscriptsClient| api.related(chat.clone()).snapshot()).unwrap();
        let held = related.observations.into_iter().map(Observation::from).find_map(|observation| match &observation {
            Observation::ChatCache { chat_id, cache, .. } if chat_id == chat => {
                support::known(cache).and_then(|cache| cache.held.clone())
            }
            _ => None,
        });
        held.is_some()
    });
}

/// At startup the hub republishes the configured providers, rebuilds in-memory model lookup state, and reads
/// observations again as it takes on its workers. Compare the providers too, apart from those fresh revisions and the
/// revision of the list itself.
fn kept(mut records: Records) -> Records {
    for provider in &mut records.providers {
        provider.rev = Rev::default();
    }
    Records { model_lists: Vec::new(), observations: Vec::new(), rev: Rev::default(), ..records }
}
