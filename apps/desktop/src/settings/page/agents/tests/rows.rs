use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::account_limits::Heard;
use protocol::fixtures::account;
use protocol::fixtures::limits::{heard, share};
use protocol::model::limits::{A_WEEK, FIVE_HOURS};
use protocol::model::{Account, AccountId, HeldLogin};

use super::super::kept::Kept;
use super::super::row::changes_at_ms;
use super::super::words;
use super::made_up::{DAY_MS, MINUTE_MS, NOW_MS, added};

#[gpui_kit::test]
fn disconnecting_with_no_hub_to_ask_says_so_under_that_accounts_row_alone(cx: &mut TestAppContext) {
    let kept = cx.new(|_| Kept::default());

    kept.update(cx, |kept, cx| kept.disconnect(AccountId::from("a"), cx));

    kept.read_with(cx, |kept, _| {
        assert_eq!(kept.not_disconnected(&AccountId::from("a")), Some(words::NO_HUB_TO_DISCONNECT));
        assert_eq!(kept.not_disconnected(&AccountId::from("b")), None);
    });
}

#[test]
fn the_rows_are_drawn_again_as_what_they_say_of_a_time_changes() {
    let midnight_ms = Some(NOW_MS + 9 * 60 * MINUTE_MS);
    let changes_with =
        |accounts: &[&Account], limits: &Heard| changes_at_ms(limits, accounts.iter().copied(), NOW_MS, midnight_ms);
    let changes = |accounts: &[&Account]| changes_with(accounts, &Heard::default());
    let held = |ends_at_ms| Account {
        held_login: Some(HeldLogin { connected_at_ms: 0, ends_at_ms: Some(ends_at_ms) }),
        ..added("b", "Work")
    };

    assert_eq!(changes(&[&account("a")]), None, "a row that says nothing of a time");
    let used = Account { used_at_ms: Some(NOW_MS - 125 * MINUTE_MS), ..account("a") };
    assert_eq!(changes(&[&used]), midnight_ms, "as its card's today becomes yesterday");
    assert_eq!(
        changes(&[&held(NOW_MS + 30 * DAY_MS + 3 * 60 * MINUTE_MS)]),
        Some(NOW_MS + 3 * 60 * MINUTE_MS),
        "as it warns"
    );
    let ends_at_ms = NOW_MS + 3 * 60 * MINUTE_MS;
    let lasting_a_day = Account {
        held_login: Some(HeldLogin { connected_at_ms: ends_at_ms - DAY_MS, ends_at_ms: Some(ends_at_ms) }),
        ..added("d", "Day")
    };
    assert_eq!(
        changes(&[&lasting_a_day]),
        Some(NOW_MS + 60 * MINUTE_MS),
        "as one that lasts a day warns, 2 hours before"
    );
    assert_eq!(changes(&[&held(NOW_MS + 10 * MINUTE_MS)]), Some(NOW_MS + 10 * MINUTE_MS), "as it ends");
    assert_eq!(changes(&[&held(NOW_MS + 20 * DAY_MS)]), midnight_ms, "as the days it has left change");
    assert_eq!(changes(&[&held(NOW_MS - 1), &account("c")]), None, "once it has ended, nothing changes");
    let limited =
        heard([("d", vec![share(FIVE_HOURS, 40, NOW_MS - 1), share(FIVE_HOURS, 40, NOW_MS + 5 * MINUTE_MS)])]);
    assert_eq!(changes_with(&[&account("d")], &limited), Some(NOW_MS + 5 * MINUTE_MS), "as a limit shown starts again");
    let weeks = heard([("e", vec![share(A_WEEK, 40, NOW_MS + 3 * DAY_MS)])]);
    assert_eq!(
        changes_with(&[&account("e")], &weeks),
        midnight_ms,
        "as the day its card says it starts again on is named otherwise"
    );
}
