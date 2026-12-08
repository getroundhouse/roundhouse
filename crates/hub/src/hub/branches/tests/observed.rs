use std::sync::Arc;

use protocol::fixtures;
use protocol::model::{Branches, Head, Level, Observation, Observed, WorkspaceId};
use protocol::worker::WorkerFrame;
use rusqlite::Connection;

use crate::hub::Hub;
use crate::hub::observations::{ChildWorktreeBranches, ChildWorktreeKey, WorkspaceBranches};
use crate::hub::tests::{hub_in_again, hub_with_worktree, taking_worker};
use crate::store::BEFORE_BRANCHES_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::now_ms;
use crate::store::older::store_from_before;
use crate::store::tests::another_workspace;
use crate::worker_link::WorkerLink;

fn on(name: &str) -> Branches {
    Branches { head: Head::Branch { name: name.into() }, had: Vec::new() }
}

async fn listed(hub: &Hub) -> Option<Observed<Branches>> {
    let (listed, _) = hub.observations_at(&Level::Workspace { id: "w".into() }).await.unwrap();
    listed.into_iter().find_map(|observation| {
        let Observation::WorkspaceBranches { branches, .. } = observation else { return None };
        Some(branches)
    })
}

async fn gone(hub: &Hub, link: &Arc<WorkerLink>) {
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    let provider = hub.provider(&workspace.provider).unwrap();
    hub.worker_gone(&"w".into(), link, provider.as_ref(), &workspace.instance_id).await;
}

#[tokio::test]
async fn branches_are_current_while_the_worker_watches_and_as_of_when_it_went() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (link, _) = taking_worker(&hub);
    let ready = hub.ready_workspace(&"w".into()).await.unwrap();

    hub.watch_branches(&ready, &link).await;
    hub.branches_frame(&"w".into(), &link, WorkerFrame::Branches { branches: on("aspen") }).await;
    let watched = listed(&hub).await;
    let before = now_ms();
    gone(&hub, &link).await;
    let after_it = listed(&hub).await;

    assert_eq!(watched, Some(Observed::Current { value: on("aspen") }));
    let Some(Observed::AsOf { value, as_of_ms }) = after_it else { panic!("{after_it:?}") };
    assert_eq!(value, on("aspen"));
    assert!(as_of_ms >= before, "as of when the worker went, not of the read");
}

#[tokio::test]
async fn branches_are_kept_across_a_restart_as_of_their_read() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let before = now_ms();
    hub.branches_known(&"w".into(), on("aspen")).await;
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    let Some(Observed::AsOf { value, as_of_ms }) = listed(&again).await else { panic!("not as of a read") };
    assert_eq!(value, on("aspen"));
    assert!(as_of_ms >= before);
}

#[tokio::test]
async fn a_workspace_from_before_opens_with_its_branches_not_known_and_its_link_kept() {
    let dir = tempfile::tempdir().unwrap();
    let rows = r#"UPDATE workspaces SET branches = '{"head":{"kind":"branch","name":"aspen"},"had":[]}',
            pull_request_link = '{"repository":"o/r","number":7,"url":"https://github.com/o/r/pull/7","uncommitted":2}',
            pull_request_branch = 'aspen'
            WHERE id = 'w';"#;
    drop(store_from_before(dir.path(), BEFORE_BRANCHES_OBSERVED, rows));

    let hub = hub_in_again(dir.path());

    let db = Connection::open(dir.path().join("hub.db")).unwrap();
    let columns = |table: &str| -> Vec<String> {
        let mut statement = db.prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).unwrap();
        statement.query_map([], OneValue::read).unwrap().map(Result::unwrap).collect()
    };
    assert!(!columns("workspaces").iter().any(|column| column == "branches"));
    assert!(!columns("child_worktrees").iter().any(|column| column == "branches"));
    let stored: String =
        db.query_row("SELECT pull_request_link FROM workspaces WHERE id = 'w'", [], OneValue::read).unwrap();
    assert_eq!(stored, r#"{"repository":"o/r","number":7,"url":"https://github.com/o/r/pull/7"}"#);
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    assert_eq!(workspace.pull_request_linked().map(|link| link.number.get()), Some(7));
    assert_eq!(workspace.pull_request_branch.as_ref().map(ToString::to_string).as_deref(), Some("aspen"));
    assert_eq!(listed(&hub).await, None, "not known");
    assert_eq!(hub.branches_of(&"w".into()), None);
}

/// Archiving forgets only the workspace's branches, since a branch another worktree had is still the workspace's.
#[tokio::test]
async fn branches_are_forgotten_as_the_workspace_is_removed_and_with_what_the_database_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    another_workspace(&hub.store, "gone");
    for id in ["c", "d"] {
        hub.store.insert_child(&fixtures::child_worktree(id), &id.into()).unwrap();
    }
    let child = |workspace_id: &str, id: &str| ChildWorktreeKey { workspace_id: workspace_id.into(), id: id.into() };
    hub.branches_known(&"w".into(), on("aspen")).await;
    hub.child_branches_known(&"w".into(), "c".into(), on("alder/x")).await;

    hub.worktree_observations_gone(&"w".into()).await;
    let archiving = (hub.branches_of(&"w".into()), hub.observations.keeps::<ChildWorktreeBranches>(&child("w", "c")));
    hub.branches_known(&"gone".into(), on("birch")).await;
    hub.child_branches_known(&"gone".into(), "d".into(), on("birch/x")).await;
    hub.workspace_observations_gone(&"w".into()).await;
    let removing = hub.observations.keeps::<ChildWorktreeBranches>(&child("w", "c"));
    hub.observations_written().await;
    drop(hub);
    let db = Connection::open(dir.path().join("hub.db")).unwrap();
    db.execute_batch("DELETE FROM child_worktrees WHERE id = 'd'; DELETE FROM workspaces WHERE id = 'gone';").unwrap();
    let again = hub_in_again(dir.path());

    assert_eq!(archiving, (None, true));
    assert!(!removing);
    assert!(!again.observations.keeps::<WorkspaceBranches>(&WorkspaceId::from("gone")), "no such workspace");
    assert!(!again.observations.keeps::<ChildWorktreeBranches>(&child("gone", "d")), "no such worktree");
}
