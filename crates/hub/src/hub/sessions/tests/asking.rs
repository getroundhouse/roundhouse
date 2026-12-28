use protocol::client::HubNotice;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AskingToCompact, Session, SessionId, SessionStatus};
use protocol::prompt::Prompt;

use crate::hub::stand_in_workers::{TIMEOUT, a_chat, hub_with_stand_in_workers, sends, the_agent_says};

async fn told(feed: &mut crate::hub::Notices, chat: &SessionId, wanted: impl Fn(&Session) -> bool) -> Session {
    let next = async {
        loop {
            if let Ok(HubNotice::Session(told)) = feed.recv().await.map(std::sync::Arc::unwrap_or_clone)
                && told.id == *chat
                && wanted(&told)
            {
                return told;
            }
        }
    };
    waiting::task::for_signal("the feed to tell of it", next).await
}

#[tokio::test]
async fn the_feed_tells_of_a_prompt_until_the_agent_takes_it_and_the_hub_is_busy_during_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the hub to be idle", || hub.status().is_idle()).await;
    let mut feed = hub.subscribe_feed();

    let working = sends(&hub, &chat.id, Prompt::new("work")).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: working }]).await;
    assert!(!hub.status().is_idle(), "on the turn");

    let steered = sends(&hub, &chat.id, Prompt::new("steered")).await;
    told(&mut feed, &chat.id, |told| told.untaken.as_deref() == Some(&[steered][..])).await;
    let compacting = hub.scheduled_session(&chat.id).await.unwrap().view().borrow().compacting;
    assert_eq!(compacting, AskingToCompact::AfterTheTurn);
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: steered }]).await;
    let taken = told(&mut feed, &chat.id, |told| told.untaken.as_deref() == Some(&[][..])).await;
    assert_eq!(taken.status, SessionStatus::Running, "before its turn has ended");

    the_agent_says(&hub, &asked, &chat.id, [turn_ended(TurnOutcome::Success)]).await;
    waiting::task::until(TIMEOUT, "the hub to be idle again", || hub.status().is_idle()).await;
}
