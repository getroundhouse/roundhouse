use std::sync::Arc;

use protocol::client::prompts::PromptsClient;
use protocol::model::{ClientMessageId, ModelName, QueuedCompaction};
use protocol::prompt::{ModelSelection, Prompt};

use crate::hub::Hub;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers, sends, the_agent_says};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::scheduling::{Refusal, SubmitError, Timing};

/// Its worker never connects, so whatever is sent waits.
async fn send(hub: &Arc<Hub>, id: &str, text: &str, timing: Timing) -> Result<bool, SubmitError> {
    let choice = hub.store.chat_selection(&"s".into()).unwrap();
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

#[tokio::test]
async fn a_retry_gets_the_first_answer_even_if_the_hub_restarted_and_the_model_has_gone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    assert!(!send(&hub, "later", "first", Timing::Later).await.unwrap());
    drop(hub);

    let hub = hub_in_again(dir.path());
    let gone = ModelSelection { model: ModelName::named("gone"), ..hub.store.chat_selection(&"s".into()).unwrap() };
    assert!(send_with(&hub, "new", "second", Timing::Later, gone.clone()).await.is_err());
    assert!(send_with(&hub, "later", "first", Timing::Later, gone).await.unwrap());
    assert_eq!(hub.store.queued(&"s".into()).unwrap().len(), 1);
}

#[tokio::test]
async fn the_first_prompt_names_the_chat_and_its_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    send(&hub, "first", "Name both", Timing::Now).await.unwrap();
    let chat = hub.store.chat(&"s".into()).unwrap();
    assert!(chat.title.is_some());
    assert!(hub.workspace(&chat.workspace_id).await.unwrap().title.is_some());
}

#[tokio::test]
async fn compact_is_queued_once_however_its_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let work = sends(&hub, &chat.id, Prompt::new("Review it")).await;
    the_agent_says(&hub, &asked, &chat.id, [protocol::event::EventBody::PromptTaken { prompt: work }]).await;
    let api = PromptsClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    let compact = || api.compact(chat.id.clone(), "button".into(), Some(" The tests ".into()));

    let prompt = Prompt::new("/compact The API");
    hub.submit_prompt(chat.id.clone(), "typed".into(), prompt, Timing::Later, None).await.unwrap();
    compact().await.unwrap().unwrap();
    let queued = || hub.store.queued(&chat.id).unwrap().into_iter().map(|q| (q.id, q.compaction)).collect::<Vec<_>>();
    let wanted = Some(QueuedCompaction { keeping: Some("The API".into()) });
    assert_eq!(queued(), [(ClientMessageId::from("typed"), wanted)]);

    hub.withdraw_queued(chat.id.clone(), "typed".into(), protocol::prompt::PromptFrom::Person).await.unwrap();
    compact().await.unwrap().unwrap();
    compact().await.unwrap().unwrap();
    let wanted = Some(QueuedCompaction { keeping: Some("The tests".into()) });
    assert_eq!(queued(), [(ClientMessageId::from("button"), wanted)]);
}

#[tokio::test]
async fn theres_nothing_to_compact_before_the_agent_has_a_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let typed = send(&hub, "typed", "/compact", Timing::Now).await;
    assert!(matches!(typed, Err(SubmitError::Refused(Refusal::NothingToCompact))), "{typed:?}");
    let api = PromptsClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    let refused = api.compact("s".into(), "button".into(), None).await.unwrap();
    assert!(matches!(refused, Err(protocol::client::chats::ChatRefusal::Conflict(_))));
    assert!(hub.store.queued(&"s".into()).unwrap().is_empty());
}
