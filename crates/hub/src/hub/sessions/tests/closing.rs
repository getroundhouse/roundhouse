use protocol::client::{ErrorCode, HubNotice};
use protocol::model::{AnswerSoFar, DecisionDraft, DraftToKeep, RecordKey, SoFar};
use protocol::prompt::{ModelSelection, Prompt};

use crate::hub::tests::hub_in;
use crate::scheduling::{SubmitError, Timing};

#[tokio::test]
async fn closing_an_unused_chat_deletes_it_and_ends_its_task() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let handle = hub.scheduled_session(&"s".into()).await.unwrap();
    let mut view = handle.view();
    let mut feed = hub.subscribe_feed();

    let closed = hub.session_close("s".into()).await.unwrap();

    assert!(closed.is_open(), "the reply is the chat as it was");
    let mut told = std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone));
    let removed = told.find_map(|notice| {
        let HubNotice::Removed { record, rev } = notice else { return None };
        Some((record, rev > closed.rev))
    });
    assert_eq!(removed, Some((RecordKey::Session { id: "s".into() }, true)));

    let ended = async { while view.changed().await.is_ok() {} };
    waiting::task::for_signal("the chat's task never ended", ended).await;
    assert!(matches!(hub.scheduled_session(&"s".into()).await, Err(SubmitError::Closing)));
    assert_eq!(hub.session_get("s".into()).await.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn closing_a_used_chat_clears_what_was_typed_and_reopening_leaves_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let choice = ModelSelection::execution(&hub.session_get("s".into()).await.unwrap());
    for (id, timing) in [("now", Timing::Now), ("later", Timing::Later)] {
        let prompt = Prompt::new(id).with_selection(choice.clone());
        hub.submit_prompt("s".into(), id.into(), prompt, timing, None).await.unwrap();
    }
    let answers = vec![AnswerSoFar { typed: "half".into(), ..AnswerSoFar::default() }];
    let typed = DecisionDraft { approval_id: "q".into(), so_far: SoFar::Answers { answers } };
    hub.session_decision_draft("s".into(), Some(typed)).await.unwrap();
    hub.session_draft("s".into(), DraftToKeep::new("unsent"), None).await.unwrap();

    let closed = hub.session_close("s".into()).await.unwrap();
    assert!(!closed.is_open());
    assert!(closed.draft.is_empty());
    assert_eq!(closed.decision_draft, None);

    let open = hub.session_reopen("s".into()).await.unwrap();
    assert!(open.is_open());
    assert!(open.queue_held);
    assert_eq!(open.queued.iter().map(|q| q.client_msg_id.as_str()).collect::<Vec<_>>(), ["later"]);
}
