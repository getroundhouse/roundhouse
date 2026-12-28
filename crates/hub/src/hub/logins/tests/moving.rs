use protocol::capability::conversation::Start;
use protocol::client::ErrorCode;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::SessionId;
use protocol::prompt::Prompt;
use protocol::worker::sessions::StopRequest;
use test_worker::SessionCommand;

use super::two_accounts::{TwoAccounts, cold};
use crate::hub::stand_in_workers::{sends, the_agent_says};

fn started_on(accounts: &TwoAccounts) -> Vec<Start> {
    accounts.chats.asked.launches(&accounts.chat).into_iter().map(|spec| spec.start).collect()
}

/// How often the hub asked for the chat's agent to be ended.
fn ends(accounts: &TwoAccounts) -> usize {
    let commanded = accounts.chats.asked.worker(&accounts.workspace.id).commanded();
    let ends = |(to, command): &(SessionId, SessionCommand)| {
        *to == accounts.chat && matches!(command, SessionCommand::Stop(StopRequest::IfIdle(_) | StopRequest::End(_)))
    };
    commanded.iter().filter(|command| ends(command)).count()
}

#[tokio::test]
async fn a_moved_chat_resumes_under_its_account_and_goes_back_once_moved_back() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);

    let moved = chats.assign(chat, &accounts.personal.id, false).await.unwrap();
    let under_personal = chats.token_in_turn(chat, None).await;
    let back = chats.assign(chat, &accounts.work.id, false).await.unwrap();
    let under_work = chats.token_in_turn(chat, None).await;

    assert_eq!(moved.hub_account(), Some(&accounts.personal.id));
    assert_eq!(moved.account.as_ref(), Some(&accounts.personal.id), "the record names the account it goes on under");
    assert_eq!(under_personal.as_deref(), Some("personal-token"));
    assert_eq!((back.hub_account(), back.account.as_ref()), (Some(&accounts.work.id), Some(&accounts.work.id)));
    assert_eq!(under_work.as_deref(), Some("work-token"));
    assert_eq!(ends(&accounts), 2, "each move ended the agent under the other account");
    assert_eq!(chats.launches(chat), [false, true, true], "each move resumed it");
    let opened = chats.log(chat).into_iter().find_map(|e| {
        let EventBody::AgentInit { agent_session_id, .. } = e.body else { return None };
        agent_session_id
    });
    let conversation = opened.expect("its first launch opened a conversation");
    let resumed = |start: &Start| matches!(start, Start::Resume { conversation: with, .. } if *with == conversation);
    assert!(started_on(&accounts)[1..].iter().all(resumed), "it carried on with that one");
}

#[tokio::test]
async fn a_chat_moved_to_the_account_its_on_keeps_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);

    let moved = chats.assign(chat, &accounts.work.id, false).await.unwrap();
    let kept = chats.token_in_turn(chat, None).await;

    assert_eq!((moved.hub_account(), moved.account.as_ref()), (Some(&accounts.work.id), Some(&accounts.work.id)));
    assert_eq!(kept.as_deref(), Some("work-token"));
    assert_eq!(ends(&accounts), 0, "nothing ended it");
    assert_eq!(chats.launches(chat), [false], "nothing relaunched it");
}

#[tokio::test]
async fn moving_a_chat_whose_agent_is_at_work_needs_force_and_cancels_its_turn() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);
    let prompt = sends(&chats.hub, chat, Prompt::new("work")).await;
    the_agent_says(&chats.hub, &chats.asked, chat, [EventBody::PromptTaken { prompt }]).await;

    let refused = chats.assign(chat, &accounts.personal.id, false).await.unwrap_err();
    let (unmoved, ended) = (chats.record(chat), ends(&accounts));
    let moved = chats.assign(chat, &accounts.personal.id, true).await.unwrap();
    let outcome = chats.record(chat).reply_outcome;
    let under = chats.token_in_turn(chat, None).await;

    assert_eq!((refused.code, ended), (ErrorCode::NeedsForce, 0), "{refused}");
    let work = Some(&accounts.work.id);
    assert_eq!((unmoved.hub_account(), unmoved.account.as_ref()), (work, work), "nothing changed");
    let personal = Some(&accounts.personal.id);
    assert_eq!((moved.hub_account(), moved.account.as_ref()), (personal, personal));
    assert_eq!(outcome, Some(TurnOutcome::Cancelled));
    assert_eq!(under.as_deref(), Some("personal-token"));
    assert_eq!(chats.launches(chat), [false, true]);
}

#[tokio::test]
async fn the_first_request_after_a_move_isnt_taken_for_one_that_found_the_cache_expired() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);

    chats.assign(chat, &accounts.personal.id, false).await.unwrap();
    waiting::task::wait("the move to forget the cache", || chats.cache_held(chat).is_none()).await;
    let after_the_move = chats.token_in_turn(chat, Some(cold())).await;

    assert_eq!(after_the_move.as_deref(), Some("personal-token"));
    assert_eq!(chats.found_expired(chat), []);
}
