use protocol::capability::conversation::Start;
use protocol::client::accounts::AccountConnect;
use protocol::client::chat_controls::{ChatControlsClient, MoveRefusal};
use protocol::client::chats::ChatRefusal;
use protocol::client::prompts::{PromptsClient, Saved, Timing};
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{AccountSource, AgentKind, ChatId, LoginToken, RunId};
use protocol::prompt::Prompt;
use protocol::worker::executions::StopRequest;
use test_worker::ExecutionCommand;

use super::two_accounts::{TwoAccounts, cold};
use crate::hub::stand_in_workers::{sends, the_agent_says};
use crate::hub::tests::{hub_in, until_chat};

fn started_on(accounts: &TwoAccounts) -> Vec<Start> {
    accounts.chats.asked.launches(&accounts.chat).into_iter().map(|spec| spec.start).collect()
}

/// How often the hub asked for the chat's agent to be ended.
fn ends(accounts: &TwoAccounts) -> usize {
    let commanded = accounts.chats.asked.worker(&accounts.workspace.id).commanded();
    let ends = |(to, command): &(ChatId, ExecutionCommand)| {
        *to == accounts.chat && matches!(command, ExecutionCommand::Stop(StopRequest::IfIdle(_) | StopRequest::End(_)))
    };
    commanded.iter().filter(|command| ends(command)).count()
}

#[tokio::test]
async fn a_move_cannot_pass_a_launch_the_worker_has_yet_to_report() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let agent = AgentKind::Claude;
    let connect = AccountConnect { agent, name: "Work".into(), token: LoginToken::new("work-token"), account: None };
    let work = hub.account_connect(connect).await.unwrap();
    let id = ChatId::from("s");
    let chat = hub.scheduler(&id).await.unwrap();
    let run = chat.change(move |store, chat| store.start_run(chat, agent, None)).await.unwrap().unwrap();
    let client = ChatControlsClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));

    for interrupt in [None, Some(run)] {
        let moved = client.assign_account(id.clone(), work.id.clone(), interrupt).await.unwrap();
        assert!(matches!(moved, Err(MoveRefusal::Refused(ChatRefusal::Conflict(_)))));
        assert_eq!(hub.store.saved_schedule(&id).unwrap().launch, Some(run));
        assert_eq!(hub.store.chat_account(&id).unwrap(), None);
    }
}

#[tokio::test]
async fn a_moved_chat_resumes_under_its_account_and_goes_back_once_moved_back() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);

    chats.assign(chat, &accounts.personal.id, None).await.unwrap();
    let moved = chats.controls(chat).await.agent.account;
    let under_personal = chats.token_in_turn(chat, None).await;
    chats.assign(chat, &accounts.work.id, None).await.unwrap();
    let back = chats.controls(chat).await.agent.account;
    let under_work = chats.token_in_turn(chat, None).await;

    assert_eq!(moved.source, Some(AccountSource::Hub));
    assert_eq!(moved.id.as_ref(), Some(&accounts.personal.id), "the record names the account it goes on under");
    assert_eq!(under_personal.as_deref(), Some("personal-token"));
    assert_eq!((back.source, back.id.as_ref()), (Some(AccountSource::Hub), Some(&accounts.work.id)));
    assert_eq!(under_work.as_deref(), Some("work-token"));
    assert_eq!(ends(&accounts), 2, "each move ended the agent under the other account");
    assert_eq!(chats.launches(chat), [false, true, true], "each move resumed it");
    let opened = chats.log(chat).into_iter().find_map(|e| {
        let EventBody::AgentInit { agent_conversation_id, .. } = e.body else { return None };
        agent_conversation_id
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

    chats.assign(chat, &accounts.work.id, None).await.unwrap();
    let moved = chats.controls(chat).await.agent.account;
    let kept = chats.token_in_turn(chat, None).await;

    assert_eq!((moved.source, moved.id.as_ref()), (Some(AccountSource::Hub), Some(&accounts.work.id)));
    assert_eq!(kept.as_deref(), Some("work-token"));
    assert_eq!(ends(&accounts), 0, "nothing ended it");
    assert_eq!(chats.launches(chat), [false], "nothing relaunched it");
}

async fn asks_to_interrupt(accounts: &TwoAccounts) -> RunId {
    let (chats, chat) = (&accounts.chats, &accounts.chat);
    let prompt = sends(&chats.hub, chat, Prompt::new("work")).await;
    the_agent_says(&chats.hub, &chats.asked, chat, [EventBody::PromptTaken { prompt }]).await;
    let before = chats.controls(chat).await;
    let run = before.activity.turn.unwrap().run;

    let refused = chats.assign(chat, &accounts.personal.id, None).await.unwrap_err();

    assert_eq!(refused, MoveRefusal::Interrupts(run));
    assert_eq!(ends(accounts), 0);
    assert_eq!(chats.controls(chat).await.agent.account, before.agent.account);
    run
}

#[tokio::test]
async fn confirming_a_move_cancels_the_turn_and_holds_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);
    let run = asks_to_interrupt(&accounts).await;
    let later = Prompt::new("later").with_selection(chats.controls(chat).await.composer_selection());
    let prompts = PromptsClient::new(chats.client.clone());
    assert_eq!(prompts.submit(chat.clone(), "later".into(), later, Timing::Later).await.unwrap(), Ok(Saved::Queued));
    let mut watch = chats.watch(chat).await;
    let queue = prompts.queue(chat.clone(), None).snapshot().await.unwrap();
    assert_eq!(queue.rows.len(), 1);

    chats.assign(chat, &accounts.personal.id, Some(run)).await.unwrap();

    let moved = until_chat(&mut watch, |chat| chat.agent.account.id.as_ref() == Some(&accounts.personal.id)).await;
    let activity = chats.hub.store.activity(chat).unwrap();
    assert_eq!(activity.reply, Some(TurnOutcome::Cancelled));
    assert!(activity.held());
    assert!(!moved.delivery.has_pending);
    assert_eq!(prompts.queue(chat.clone(), None).snapshot().await.unwrap(), queue);
    prompts.withdraw(chat.clone(), "later".into()).await.unwrap().unwrap();
    assert_eq!(chats.token_in_turn(chat, None).await.as_deref(), Some("personal-token"));
    assert_eq!(chats.launches(chat), [false, true]);
}

#[tokio::test]
async fn confirmation_cannot_end_a_replacement_run_or_use_a_disconnected_login() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);
    let run = asks_to_interrupt(&accounts).await;
    ChatControlsClient::new(chats.client.clone()).restart(chat.clone(), run, true).await.unwrap().unwrap();
    let prompt = sends(&chats.hub, chat, Prompt::new("more work")).await;
    the_agent_says(&chats.hub, &chats.asked, chat, [EventBody::PromptTaken { prompt }]).await;
    let turn = chats.controls(chat).await.activity.turn.unwrap();
    assert_ne!(turn.run, run);

    let stale = chats.assign(chat, &accounts.personal.id, Some(run)).await;
    assert!(matches!(stale, Err(MoveRefusal::Refused(ChatRefusal::Conflict(_)))));
    assert_eq!(chats.controls(chat).await.activity.turn, Some(turn));
    assert_eq!(chats.assign(chat, &accounts.personal.id, None).await, Err(MoveRefusal::Interrupts(turn.run)));
    chats.hub.account_disconnect(accounts.personal.id.clone()).await.unwrap();
    let lost = chats.assign(chat, &accounts.personal.id, Some(turn.run)).await;
    assert!(matches!(lost, Err(MoveRefusal::Refused(ChatRefusal::Conflict(_)))));
    assert_eq!(ends(&accounts), 1, "only the restart ended an agent");
    assert_eq!(chats.controls(chat).await.activity.turn, Some(turn));
    assert_eq!(chats.on(chat), Some(accounts.work.id));
}

#[tokio::test]
async fn the_first_request_after_a_move_isnt_taken_for_one_that_found_the_cache_expired() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, chat) = (&accounts.chats, &accounts.chat);

    chats.assign(chat, &accounts.personal.id, None).await.unwrap();
    waiting::task::wait("the move to forget the cache", || chats.cache_held(chat).is_none()).await;
    let after_the_move = chats.token_in_turn(chat, Some(cold())).await;

    assert_eq!(after_the_move.as_deref(), Some("personal-token"));
    assert_eq!(chats.found_expired(chat), []);
}
