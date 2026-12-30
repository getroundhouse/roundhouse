use protocol::client::chat_controls::{ChatControlsClient, ChatStatus};
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::AskingToCompact;
use protocol::prompt::Prompt;

use crate::hub::stand_in_workers::{TIMEOUT, a_chat, hub_with_stand_in_workers, sends, the_agent_says};
use crate::hub::tests::{transcript, until_chat, until_sent};

#[tokio::test]
async fn the_transcript_shows_a_prompt_until_the_agent_takes_it_and_the_hub_is_busy_during_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the hub to be idle", || hub.status().is_idle()).await;

    let working = sends(&hub, &chat.id, Prompt::new("work")).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: working }]).await;
    assert!(!hub.status().is_idle(), "on the turn");

    let client = hub.seven_for_test("test", tokio::runtime::Handle::current());
    let api = ChatControlsClient::new(client.clone());
    let mut controls = api.state(chat.id.clone()).watch().await.unwrap();
    let mut log = transcript(client, &chat.id).await;
    let steered = sends(&hub, &chat.id, Prompt::new("steered")).await;
    let outstanding = until_sent(&mut log, |sent| !sent.is_empty()).await;
    assert_eq!(outstanding.iter().map(|p| p.logged).collect::<Vec<_>>(), [steered]);
    let sent = until_chat(&mut controls, |chat| chat.delivery.has_pending).await;
    assert_eq!(sent.delivery.compacting, AskingToCompact::AfterTheTurn);
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: steered }]).await;
    until_sent(&mut log, <[_]>::is_empty).await;
    let taken = until_chat(&mut controls, |chat| !chat.delivery.has_pending).await;
    assert_eq!(taken.activity.status, ChatStatus::Working, "before its turn has ended");

    the_agent_says(&hub, &asked, &chat.id, [turn_ended(TurnOutcome::Success)]).await;
    waiting::task::until(TIMEOUT, "the hub to be idle again", || hub.status().is_idle()).await;
}
