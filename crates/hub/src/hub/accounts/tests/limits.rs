use protocol::model::UsageLimit;
use rusqlite::Connection;

use super::limits_heard::in_fixed_windows;
use super::on_a_machine::the_week as week;
use crate::hub::Hub;
use crate::hub::observations::AccountLimits;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::store::BEFORE_ACCOUNT_LIMITS_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::older::store_from_before;

fn the_week() -> Vec<UsageLimit> {
    vec![week()]
}

fn heard_at(limits: Vec<UsageLimit>, heard_at_ms: i64) -> Vec<UsageLimit> {
    limits.into_iter().map(|limit| UsageLimit { heard_at_ms: Some(heard_at_ms), ..limit }).collect()
}

/// `None` for an account the list of every account's limits doesn't name.
async fn listed(hub: &Hub, account: &str) -> Option<Vec<UsageLimit>> {
    let heard = hub.limits_listed().await.unwrap();
    let of = heard.accounts.into_iter().find(|of| of.account.as_str() == account)?;
    Some(of.limits.iter().filter_map(in_fixed_windows).collect())
}

#[tokio::test]
async fn an_account_s_limits_are_kept_across_a_restart_as_of_the_newest_hearing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.hear_limits("ada".into(), crate::hub::heard_in_fixed_windows(&the_week()), false, 1_000).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    assert_eq!(listed(&again, "ada").await, Some(heard_at(the_week(), 1_000)));
}

#[tokio::test]
async fn hearing_the_same_again_tells_nobody_and_is_kept_as_heard_later() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.hear_limits("ada".into(), crate::hub::heard_in_fixed_windows(&the_week()), false, 1_000).await;
    let changes = hub.limit_changes();

    hub.hear_limits("ada".into(), crate::hub::heard_in_fixed_windows(&the_week()), false, 2_000).await;

    assert!(!changes.has_changed().unwrap(), "nothing told");
    let kept = hub.observations.value_of::<AccountLimits>(&"ada".into()).unwrap();
    let read: Vec<_> = kept.iter().filter_map(in_fixed_windows).collect();
    assert_eq!(read, heard_at(the_week(), 2_000));
    hub.observations_written().await;
    drop(hub);
    let again = hub_in_again(dir.path());
    assert_eq!(listed(&again, "ada").await, Some(heard_at(the_week(), 2_000)), "the file keeps when it was heard");
}

#[tokio::test]
async fn an_account_from_before_opens_with_its_limits_not_known() {
    let dir = tempfile::tempdir().unwrap();
    let rows = "INSERT INTO accounts (id, name) VALUES ('ada', 'Work');
                INSERT INTO account_limits (account_id, window, used_percent, heard_at_ms)
                    VALUES ('ada', 'seven_days', 100, 1000);";
    drop(store_from_before(dir.path(), BEFORE_ACCOUNT_LIMITS_OBSERVED, rows));

    let hub = hub_in_again(dir.path());

    let db = Connection::open(dir.path().join("hub.db")).unwrap();
    let table: i64 = db
        .query_row("SELECT count(*) FROM sqlite_schema WHERE name LIKE 'account_limits%'", [], OneValue::read)
        .unwrap();
    assert_eq!(table, 0, "the table and its triggers gone");
    assert_eq!(listed(&hub, "ada").await, None, "not known");
    let record = hub.store.account(&"ada".into()).unwrap().unwrap();
    assert_eq!(record.name.as_deref(), Some("Work"));
    let used_up = UsageLimit { used_percent: 100, ..week() };
    hub.hear_limits("ada".into(), crate::hub::heard_in_fixed_windows(std::slice::from_ref(&used_up)), false, 2_000)
        .await;
    assert_eq!(listed(&hub, "ada").await, Some(heard_at(vec![used_up], 2_000)));
}
