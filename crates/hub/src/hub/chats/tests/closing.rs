use protocol::client::chats::{ChatRefusal, ChatsClient};
use protocol::fixtures::pull_request_wait;
use protocol::model::{DecisionDraft, DraftToKeep, Follow, SoFar, ToldBy};
use protocol::prompt::Prompt;

use crate::hub::tests::hub_in;
use crate::scheduling::{SubmitError, Timing};
use crate::store::Creation;
use crate::store::tests::new_chat;

#[tokio::test]
async fn visiting_other_chats_reuses_abandoned_slots_and_keeps_the_live_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = "s".into();
    let live = hub.transcript(&id).await.unwrap();
    let capacity = hub.schedulers.lock().transcripts.capacity();

    for i in 0..capacity * 3 {
        let chat = new_chat(&format!("other-{i}"), "w");
        hub.store.create_chat(&chat, Creation::Seed).unwrap().unwrap();
        drop(hub.transcript(&chat.id).await.unwrap());
    }

    assert_eq!(hub.schedulers.lock().transcripts.capacity(), capacity);
    assert!(std::sync::Arc::ptr_eq(&live, &hub.transcript(&id).await.unwrap()));
    assert!(hub.schedulers.lock().scheduled.is_empty());
}

#[tokio::test]
async fn deleting_an_unused_chat_ends_both_readers_without_starting_a_scheduler() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = "s".into();
    let transcript = hub.transcript(&id).await.unwrap();
    let first = transcript.changes();
    let second = hub.transcript(&id).await.unwrap().changes();
    assert!(hub.schedulers.resident(&id).is_none());
    hub.close_chat(id.clone(), false).await.unwrap();
    assert!(first.has_changed().is_err());
    assert!(second.has_changed().is_err());
    assert!(transcript.changes().has_changed().is_err());
    assert!(hub.schedulers.resident(&id).is_none());
}

#[tokio::test]
async fn a_reader_survives_the_settled_close_of_a_used_chat() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = "s".into();
    hub.store.append(&id, None, &protocol::fixtures::request_failed("refused", None)).unwrap();
    let transcript = hub.transcript(&id).await.unwrap();
    let changes = transcript.changes();
    hub.close_chat(id.clone(), false).await.unwrap();
    waiting::task::wait("the scheduler to go away", || hub.schedulers.resident(&id).is_none()).await;
    assert!(changes.has_changed().is_ok());
    assert!(std::sync::Arc::ptr_eq(&transcript, &hub.transcript(&id).await.unwrap()));
}

#[tokio::test]
async fn closing_an_unused_chat_deletes_it_and_ends_its_task() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = "s".into();
    hub.scheduler(&id).await.unwrap();
    let mut work = hub.schedulers.observe_work(&id).unwrap();
    hub.close_chat(id, false).await.unwrap();
    waiting::task::for_signal("the scheduler to end", async { while work.changed().await.is_ok() {} }).await;
    assert!(matches!(
        hub.scheduler(&"s".into()).await,
        Err(SubmitError::Store(crate::store::StoreError::NotFound { .. }))
    ));
    assert!(hub.store.chat(&"s".into()).is_err());
}

#[tokio::test]
async fn closing_a_used_chat_asks_first_then_clears_what_was_typed_and_reopening_leaves_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = ChatsClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    let id = "s".into();
    let choice = hub.store.chat_selection(&id).unwrap();
    for (key, timing) in [("now", Timing::Now), ("later", Timing::Later)] {
        let prompt = Prompt::new(key).with_selection(choice.clone());
        hub.submit_prompt(id.clone(), key.into(), prompt, timing, None).await.unwrap();
    }
    let request = protocol::fixtures::approval_request("q", protocol::fixtures::to_run("ls"));
    hub.store.append(&id, None, &request.into()).unwrap();
    let typed = DecisionDraft {
        approval_id: "q".into(),
        so_far: SoFar::Use { chosen: None, words: "once".into(), writing: true },
    };
    assert!(hub.store.set_decision_draft(&id, &typed.approval_id, Some(&typed)).unwrap().1);
    assert!(hub.store.set_draft(&id, &DraftToKeep::new("unsent"), None).unwrap().1);
    let follow =
        Follow { chat_id: id.clone(), workspace_id: "w".into(), told_by: ToldBy::Prompt, ..pull_request_wait("f") };
    hub.store.start_follow(&follow).unwrap();

    let refused = api.close(id.clone(), false).await.unwrap();
    assert!(matches!(refused, Err(ChatRefusal::NeedsForce(_))), "{refused:?}");
    assert!(hub.store.chat(&id).unwrap().is_open());
    assert!(!hub.store.draft(&id).is_empty() && hub.store.decision_draft(&id).is_some());
    assert_eq!(hub.store.open_approvals(&id).unwrap().len(), 1);
    assert_eq!(hub.store.open_follows(&id).unwrap().len(), 1);

    api.close(id.clone(), true).await.unwrap().unwrap();
    assert!(hub.store.open_follows(&id).unwrap().is_empty());
    assert!(!hub.store.chat(&id).unwrap().is_open());
    assert!(hub.store.draft(&id).is_empty());
    assert!(hub.store.decision_draft(&id).is_none());
    api.reopen(id.clone()).await.unwrap().unwrap();
    assert!(hub.store.chat(&id).unwrap().is_open());
    assert!(hub.store.activity(&id).unwrap().held());
    let queued = hub.store.queued(&id).unwrap();
    assert_eq!(queued.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(), ["later"]);
}
