use std::sync::Arc;

use protocol::model::{ClientMessageId, ModelName, QueuedCompaction, Session};
use protocol::prompt::{ModelSelection, Prompt};

use crate::hub::Hub;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::scheduling::{Refusal, SubmitError, Timing};

/// Its worker never connects, so whatever is sent waits.
async fn chat(hub: &Hub) -> Session {
    hub.session_get("s".into()).await.unwrap()
}

async fn send(hub: &Arc<Hub>, id: &str, text: &str, timing: Timing) -> Result<bool, SubmitError> {
    let choice = ModelSelection::execution(&chat(hub).await);
    send_with(hub, id, text, timing, choice).await
}

async fn send_with(
    hub: &Arc<Hub>,
    id: &str,
    text: &str,
    timing: Timing,
    choice: ModelSelection,
) -> Result<bool, SubmitError> {
    let prompt = Prompt::new(text).with_selection(choice);
    Ok(hub.submit_prompt("s".into(), id.into(), prompt, timing, None).await?.again)
}

/// Its agent has opened a conversation, so there's something to compact.
fn with_a_conversation(dir: &std::path::Path) -> Arc<Hub> {
    let hub = hub_in(dir);
    hub.store.holding_writes().execute_batch("UPDATE chat_execution SET agent_opened = 1").unwrap();
    hub
}

#[tokio::test]
async fn a_retry_gets_the_first_answer_even_if_the_hub_restarted_and_the_model_has_gone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    assert!(!send(&hub, "later", "first", Timing::Later).await.unwrap());
    drop(hub);

    let hub = hub_in_again(dir.path());
    let gone = ModelSelection { model: ModelName::named("gone"), ..ModelSelection::execution(&chat(&hub).await) };
    assert!(send_with(&hub, "new", "second", Timing::Later, gone.clone()).await.is_err());
    assert!(send_with(&hub, "later", "first", Timing::Later, gone).await.unwrap());
    assert_eq!(chat(&hub).await.queued.len(), 1);
}

#[tokio::test]
async fn the_first_prompt_names_the_chat_and_its_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    send(&hub, "first", "Name both", Timing::Now).await.unwrap();
    let chat = chat(&hub).await;
    assert!(chat.title.is_some());
    assert!(hub.workspace(&chat.workspace_id).await.unwrap().title.is_some());
}

#[tokio::test]
async fn compact_is_queued_once_however_its_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let hub = with_a_conversation(dir.path());

    send(&hub, "typed", "/compact The API", Timing::Later).await.unwrap();
    hub.session_compact("s".into(), Some("button".into()), Some("The tests".into())).await.unwrap();

    let queued = chat(&hub).await.queued;
    let found: Vec<_> = queued.iter().map(|q| (&q.client_msg_id, &q.compaction)).collect();
    let wanted = Some(QueuedCompaction { keeping: Some("The API".into()) });
    assert_eq!(found, [(&ClientMessageId::from("typed"), &wanted)]);
}

#[tokio::test]
async fn theres_nothing_to_compact_before_the_agent_has_a_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let typed = send(&hub, "typed", "/compact", Timing::Now).await;
    assert!(matches!(typed, Err(SubmitError::Refused(Refusal::NothingToCompact))), "{typed:?}");
    assert!(chat(&hub).await.queued.is_empty());
}
