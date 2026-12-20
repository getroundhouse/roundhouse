use protocol::capability::Report;
use protocol::fixtures::limits::share;
use protocol::model::limits::{A_WEEK, Limit};
use rusqlite::Connection;

use super::on_a_machine::{a_turn_hearing, named, on_a_machine, the_week as week, without_when};
use crate::hub::observations::AccountLimits;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers, logged_in_as, the_agent_reports};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::hub::{Hub, LimitsTold};
use crate::store::BEFORE_ACCOUNT_LIMITS_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::older::store_from_before;

fn the_week() -> Vec<Limit> {
    vec![week()]
}

fn heard_at(limits: Vec<Limit>, heard_at_ms: i64) -> Vec<Limit> {
    limits.into_iter().map(|limit| Limit { heard_at_ms: Some(heard_at_ms), ..limit }).collect()
}

/// `None` for an account the list of every account's limits doesn't name.
async fn listed(hub: &Hub, account: &str) -> Option<Vec<Limit>> {
    let heard = hub.limits_listed().await.unwrap();
    Some(heard.accounts.into_iter().find(|of| of.account.as_str() == account)?.limits)
}

#[tokio::test]
async fn an_account_s_limits_are_kept_across_a_restart_as_of_the_newest_hearing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.hear_limits("ada".into(), LimitsTold::some(the_week()), 1_000).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    assert_eq!(listed(&again, "ada").await, Some(heard_at(the_week(), 1_000)));
}

#[tokio::test]
async fn hearing_the_same_again_tells_nobody_and_is_kept_as_heard_later() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.hear_limits("ada".into(), LimitsTold::some(the_week()), 1_000).await;
    let changes = hub.limit_changes();

    // Nor does a limit said to be gone that the account never had, as an agent says each time it hears there's none.
    let again = LimitsTold { gone: vec!["credits".into()], ..LimitsTold::some(the_week()) };
    hub.hear_limits("ada".into(), again, 2_000).await;

    assert!(!changes.has_changed().unwrap(), "nothing told");
    let kept = hub.observations.value_of::<AccountLimits>(&"ada".into()).unwrap();
    assert_eq!(kept, heard_at(the_week(), 2_000));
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
    let used_up = share(A_WEEK, 100, 9_000);
    hub.hear_limits("ada".into(), LimitsTold::some(vec![used_up.clone()]), 2_000).await;
    assert_eq!(listed(&hub, "ada").await, Some(heard_at(vec![used_up], 2_000)));
}

#[tokio::test]
async fn a_limit_an_agent_says_has_gone_is_forgotten_and_the_accounts_others_stay() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    on_a_machine(&hub, &workspace.id, &asked, logged_in_as("ada@example.com", "Max"));
    let credits = Limit { id: "credits".into(), ..week() };
    a_turn_hearing(&hub, &asked, &chat.id, vec![week(), credits]).await;
    named(&hub, &chat.id, |account| account.limits.len() == 2).await;

    let gone = Report::AccountLimits { limits: Vec::new(), complete: false, gone: vec!["credits".into()] };
    the_agent_reports(&hub, &asked, &chat.id, gone).await;

    let account = named(&hub, &chat.id, |account| account.limits.len() == 1).await;
    assert_eq!(without_when(&account.limits), [week()]);
}
