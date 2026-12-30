use protocol::client::accounts::Choice;
use protocol::client::chat_controls::ChatStatus;
use protocol::fixtures::limits::share;
use protocol::model::AgentKind;
use protocol::model::limits::{A_WEEK, Limit};
use protocol::prompt::Prompt;

use super::two_accounts::TwoAccounts;
use crate::hub::LimitsTold;
use crate::hub::stand_in_workers::sends;
use crate::hub::tests::until_chat;
use crate::logins::NO_ACCOUNT_TO_SPARE;
use crate::scheduling::ControlError;
use crate::store::now_ms;

#[tokio::test]
async fn a_new_chat_goes_on_the_account_with_usage_to_spare_and_with_none_stops_until_its_put_on_one() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, work, personal) = (&accounts.chats, &accounts.work.id, &accounts.personal.id);
    chats.hub.reserve_all_for_test(work.clone()).await;
    chats.hub.select_for_test(AgentKind::Claude, Choice::Automatic).await;
    let (placed, stopped) = (accounts.another_chat().await, accounts.another_chat().await);

    let placed_under = chats.token_in_turn(&placed, None).await;
    chats.hub.reserve_all_for_test(personal.clone()).await;
    let failed = chats.refused_launch(&stopped).await;
    let needing = chats.controls(&stopped).await;
    chats.assign(&stopped, work, None).await.unwrap();
    let moved = chats.controls(&stopped).await.agent.account;
    let stopped_under = chats.token_in_turn(&stopped, None).await;

    assert_eq!(placed_under.as_deref(), Some("personal-token"), "all of Work is reserved");
    assert!(chats.controls(&placed).await.agent.account.placed_automatically);
    assert!(needing.agent.account.needs_an_account && needing.agent.account.id.is_none());
    assert_eq!(needing.activity.status, ChatStatus::Failed, "as any launch that fails leaves it");
    assert!(failed.contains(NO_ACCOUNT_TO_SPARE), "{failed}");
    assert!(!moved.needs_an_account && moved.id.as_ref() == Some(work));
    assert_eq!(stopped_under.as_deref(), Some("work-token"), "a chat put on an account spends what it reserves");
    assert!(!chats.controls(&stopped).await.agent.account.placed_automatically, "the person chose it");
}

/// One whose limits nobody has heard has all of its week, as a new one has.
#[tokio::test]
async fn a_new_chat_goes_on_an_account_by_what_was_heard_of_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, work, personal) = (&accounts.chats, &accounts.work.id, &accounts.personal.id);
    let used_up = || vec![Limit { resets_at_ms: None, ..share(A_WEEK, 100, 0) }];
    chats.hub.select_for_test(AgentKind::Claude, Choice::Automatic).await;
    chats.hub.hear_limits(personal.clone(), LimitsTold::some(used_up()), now_ms()).await;
    let (placed, stopped) = (accounts.another_chat().await, accounts.another_chat().await);

    let placed_under = chats.token_in_turn(&placed, None).await;
    chats.hub.hear_limits(work.clone(), LimitsTold::some(used_up()), now_ms()).await;
    let failed = chats.refused_launch(&stopped).await;

    assert_eq!(
        placed_under.as_deref(),
        Some("work-token"),
        "Personal's week is used up, and nothing's heard of Work's"
    );
    assert!(failed.contains(NO_ACCOUNT_TO_SPARE), "{failed}");
}

/// The person can press its card the moment it shows, so nothing of the failed start can be left in the way.
#[tokio::test]
async fn a_chat_can_be_put_on_an_account_as_soon_as_it_says_it_needs_one() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, work) = (&accounts.chats, &accounts.work.id);
    for account in [work, &accounts.personal.id] {
        chats.hub.reserve_all_for_test(account.clone()).await;
    }
    chats.hub.select_for_test(AgentKind::Claude, Choice::Automatic).await;
    let (prompted, started) = (accounts.another_chat().await, accounts.another_chat().await);

    let mut watch = chats.watch(&prompted).await;
    sends(&chats.hub, &prompted, Prompt::new("go")).await;
    until_chat(&mut watch, |chat| chat.agent.account.needs_an_account).await;
    chats.assign(&prompted, work, None).await.unwrap();
    let moved = chats.controls(&prompted).await.agent.account;
    assert!(!moved.needs_an_account && moved.id.as_ref() == Some(work));

    let refused = chats.hub.scheduler(&started).await.unwrap().start_agent().await;
    assert!(matches!(&refused, Err(ControlError::Refused(why)) if why == NO_ACCOUNT_TO_SPARE), "{refused:?}");
    assert!(chats.controls(&started).await.agent.account.needs_an_account);
    chats.assign(&started, work, None).await.unwrap();
    let moved = chats.controls(&started).await.agent.account;
    assert!(!moved.needs_an_account && moved.id.as_ref() == Some(work));
}
