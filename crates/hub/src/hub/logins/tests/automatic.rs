use protocol::client::accounts::Choice;
use protocol::model::{AgentKind, LimitWindow, UsageLimit};

use super::two_accounts::TwoAccounts;
use crate::logins::NO_ACCOUNT_TO_SPARE;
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
    let needing = chats.record(&stopped);
    let moved = chats.assign(&stopped, work, false).await.unwrap();
    let stopped_under = chats.token_in_turn(&stopped, None).await;

    assert_eq!(placed_under.as_deref(), Some("personal-token"), "all of Work is reserved");
    assert!(chats.record(&placed).placed_automatically);
    assert!(needing.needs_an_account && needing.hub_account().is_none());
    assert_eq!(needing.status, protocol::model::SessionStatus::Interrupted, "as any launch that fails leaves it");
    assert!(failed.contains(NO_ACCOUNT_TO_SPARE), "{failed}");
    assert!(!moved.needs_an_account && moved.hub_account() == Some(work));
    assert_eq!(stopped_under.as_deref(), Some("work-token"), "a chat put on an account spends what it reserves");
    assert!(!chats.record(&stopped).placed_automatically, "the person chose it");
}

/// One whose limits nobody has heard has all of its week, as a new one has.
#[tokio::test]
async fn a_new_chat_goes_on_an_account_by_what_was_heard_of_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = TwoAccounts::start(dir.path()).await;
    let (chats, work, personal) = (&accounts.chats, &accounts.work.id, &accounts.personal.id);
    let used_up = || {
        vec![UsageLimit {
            window: LimitWindow::SevenDays,
            model: None,
            used_percent: 100,
            resets_at_ms: None,
            heard_at_ms: None,
        }]
    };
    chats.hub.select_for_test(AgentKind::Claude, Choice::Automatic).await;
    chats.hub.hear_limits(personal.clone(), crate::hub::heard_in_fixed_windows(&used_up()), false, now_ms()).await;
    let (placed, stopped) = (accounts.another_chat().await, accounts.another_chat().await);

    let placed_under = chats.token_in_turn(&placed, None).await;
    chats.hub.hear_limits(work.clone(), crate::hub::heard_in_fixed_windows(&used_up()), false, now_ms()).await;
    let failed = chats.refused_launch(&stopped).await;

    assert_eq!(
        placed_under.as_deref(),
        Some("work-token"),
        "Personal's week is used up, and nothing's heard of Work's"
    );
    assert!(failed.contains(NO_ACCOUNT_TO_SPARE), "{failed}");
}
