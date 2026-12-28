//! SQLite chooses how it reads, so a read that took the session's every event would still give the right answer, only
//! from far more of the database.

use rusqlite::params_from_iter;
use rusqlite::types::Null;

use super::super::failing::newest_own_failure;
use super::super::recording::REROUTES;
use super::super::{Connection, lock};
use crate::store::tests::store_with_session;
use crate::store::{approvals, builds, lines};

#[expect(
    clippy::disallowed_methods,
    reason = "SQLite fixes the reply's columns, and a step's text is its fourth, `detail`"
)]
pub(in crate::store) fn plan(conn: &Connection, sql: &str) -> Vec<String> {
    let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let nulls = params_from_iter(std::iter::repeat_n(Null, statement.parameter_count()));
    statement.query_map(nulls, |row| row.get::<_, String>(3)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_turn_card_reads_only_reroutes_since_the_previous_reply_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let plan = plan(&lock(&store.reader), REROUTES);
    assert!(
        plan.iter().any(|step| step.contains("INDEX events_by_kind (session_id=? AND kind=? AND seq>?)")),
        "{plan:?}"
    );
    assert!(plan.iter().all(|step| !step.contains("TEMP B-TREE")), "{plan:?}");
}

#[test]
fn a_read_of_some_kinds_of_event_reads_only_those_already_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let conn = lock(&store.reader);
    let all = "INDEX events_by_kind (session_id=? AND kind=?)";
    let range = "INDEX events_by_kind (session_id=? AND kind=? AND seq>? AND seq<?)";
    let reads = [
        ("prompts", lines::PROMPTS.to_string(), range),
        ("compactions", lines::COMPACTIONS.to_string(), range),
        ("newest start", builds::NEWEST_START.to_string(), all),
        ("request", approvals::REQUEST.to_string(), all),
        ("newest failure", newest_own_failure(), all),
    ];

    for (name, sql, index) in reads {
        let plan = plan(&conn, &sql);
        let of_events: Vec<_> =
            plan.iter().filter(|step| step.starts_with("SEARCH events") || step.starts_with("SCAN events")).collect();
        let by_kind = |step: &&String| step.contains(index);
        assert!(!of_events.is_empty() && of_events.iter().all(by_kind), "{name}: {plan:?}");
        assert!(plan.iter().all(|step| !step.contains("TEMP B-TREE")), "{name} sorts what it read: {plan:?}");
    }
}

#[test]
fn the_outline_finds_where_prompts_were_settled_from_the_prompts_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let plan = plan(&lock(&store.reader), &lines::SETTLEMENTS);

    assert!(plan.iter().any(|step| step.contains("INDEX prompts (doc=? AND seq>? AND seq<?)")), "{plan:?}");
    assert!(plan.iter().any(|step| step.contains("(session_id=? AND seq=?)")), "{plan:?}");
    assert!(plan.iter().all(|step| !step.contains("SCAN") && !step.contains("TEMP B-TREE")), "{plan:?}");
}
