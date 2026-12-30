//! A move or a setup an earlier hub left, which this one finds in its records.

use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Branches, Head, ObservationKey, SetupStatus, WorkspaceId, WorkspaceStatus};
use protocol::worker::setup::SetupWorkspace;
use protocol::worker::{ArchiveScript, RemoveWorkspace, RestoreWorkspace, WorktreeThere};
use test_worker::WorkerAnswer;
use tokio::sync::oneshot;

use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::{Hub, WorkspaceBranches};
use crate::lifecycle::Phase;
use crate::store::{Ended, Move};

/// As the update that began keeping phases leaves a move too.
pub(super) fn left_moving(hub: &Hub, id: &WorkspaceId, moving: Move) {
    hub.store.start_move(id, moving).unwrap().expect("a workspace that can be moved");
    let phase = if moving == Move::Archive { Phase::Removing } else { Phase::Restoring };
    let action = serde_json::json!({"id": 9, "phase": phase, "confirmed": false});
    left(hub, id, &serde_json::json!({"serial": 9, "setup": null, "action": action}));
}

fn left(hub: &Hub, id: &WorkspaceId, progress: &serde_json::Value) {
    let save = "INSERT OR REPLACE INTO workspace_progress (workspace_id, progress) VALUES (?, ?)";
    hub.store.holding_writes().execute(save, [id.as_str(), &progress.to_string()]).unwrap();
}

pub(super) fn left_archived(hub: &Hub, id: &WorkspaceId) {
    hub.store.start_move(id, Move::Archive).unwrap();
    hub.store.end_move(id, Move::Archive, Ended::Done).unwrap();
}

#[tokio::test]
async fn a_move_left_partway_ends_where_the_worktree_says_and_repeats_no_script_or_removal() {
    use WorkspaceStatus::{Archived, Ready};
    let cases = [
        (Move::Archive, true, Ready, SetupStatus::NotStarted),
        (Move::Archive, false, Archived, SetupStatus::NotStarted),
        (Move::Restore, true, Ready, SetupStatus::Succeeded),
        (Move::Restore, false, Archived, SetupStatus::NotStarted),
    ];
    for (moving, there, status, setup) in cases {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let id = WorkspaceId::from("w");
        if moving == Move::Restore {
            left_archived(&hub, &id);
        }
        left_moving(&hub, &id, moving);
        asked.on(move |_: &WorktreeThere| Some(Ok(there)));

        hub.clone().recover_workspaces().await;
        hub.setups_finished().await;

        let settled = hub.workspace(&id).await.unwrap();
        assert_eq!((settled.status, settled.setup), (status, setup), "{moving:?} with the worktree there: {there}");
        let repeated = (
            asked.requests::<ArchiveScript>().len(),
            asked.requests::<RemoveWorkspace>().len(),
            asked.requests::<RestoreWorkspace>().len(),
        );
        assert_eq!(repeated, (0, 0, 0), "{moving:?} with the worktree there: {there}");
    }
}

#[tokio::test]
async fn a_worker_that_cant_say_whether_the_worktree_is_there_is_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let id = WorkspaceId::from("w");
    left_moving(&hub, &id, Move::Archive);
    let asked_before = AtomicBool::new(false);
    asked.on(move |_: &WorktreeThere| {
        let again = asked_before.swap(true, Ordering::SeqCst);
        Some(if again { Ok(false) } else { Err(ApiError::new(ErrorCode::Worker, "the disk is busy")) })
    });
    hub.ensure_worker(&id).await.unwrap();
    tokio::time::pause();

    hub.clone().recover_workspaces().await;

    assert_eq!(asked.requests::<WorktreeThere>().len(), 2);
    assert_eq!(hub.workspace(&id).await.unwrap().status, WorkspaceStatus::Archived);
}

/// Its script went with the worker, and may have done part of its work, so it isn't run again unasked.
#[tokio::test]
async fn a_setup_left_running_on_a_worker_that_has_gone_ends_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let id = WorkspaceId::from("w");
    let running = r#"UPDATE workspaces SET setup = '{"state":"running"}' WHERE id = ?"#;
    hub.store.holding_writes().execute(running, [id.as_str()]).unwrap();
    left(&hub, &id, &serde_json::json!({"serial": 9, "setup": 9, "action": null}));

    hub.clone().recover_workspaces().await;

    assert_eq!(hub.workspace(&id).await.unwrap().setup, SetupStatus::Failed { code: None });
    assert!(asked.requests::<SetupWorkspace>().is_empty());
}

/// The worktree may be back, so nothing says the restore failed until the hub has looked.
#[tokio::test]
async fn after_a_disconnect_during_restore_the_hub_checks_for_the_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let id = WorkspaceId::from("w");
    left_archived(&hub, &id);
    let (_unsent, answer) = oneshot::channel();
    let answer = Mutex::new(Some(answer));
    asked.registry.on(move |_: &RestoreWorkspace| Some(WorkerAnswer::Later(answer.lock().take()?)));
    asked.on(|_: &WorktreeThere| Some(Ok(true)));
    let restoring = tokio::spawn({
        let (hub, id) = (hub.clone(), id.clone());
        async move { hub.workspace_restore(id).await }
    });
    waiting::task::wait("the restore to be asked for", || !asked.requests::<RestoreWorkspace>().is_empty()).await;

    let worker = asked.worker(&id);
    worker.hang_up();
    restoring.await.unwrap().unwrap_err();
    let meanwhile = hub.workspace(&id).await.unwrap().status;
    waiting::task::wait("the connection to end", || hub.running_worker(&id).is_none()).await;
    tokio::time::pause();
    worker.dial_again().await;
    let mut view = hub.workspace_lifecycle(&id).await.unwrap().view();
    view.wait_for(|view| view.action().is_none()).await.unwrap();

    assert_eq!(meanwhile, WorkspaceStatus::Restoring);
    assert_eq!(hub.workspace(&id).await.unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(asked.requests::<RestoreWorkspace>().len(), 1);
}

#[tokio::test]
async fn a_restore_the_worker_refuses_leaves_the_workspace_archived_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let id = WorkspaceId::from("w");
    left_archived(&hub, &id);
    asked.on(|_: &RestoreWorkspace| Some(Err(ApiError::new(ErrorCode::Worker, "the branch has gone"))));

    let refused = hub.workspace_restore(id.clone()).await.unwrap_err();

    assert_eq!(refused.message, "the branch has gone");
    assert_eq!(hub.workspace(&id).await.unwrap().status, WorkspaceStatus::Archived);
}

#[tokio::test]
async fn a_restore_that_leaves_no_worktree_forgets_what_was_said_of_it_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let id = WorkspaceId::from("w");
    left_archived(&hub, &id);
    left_moving(&hub, &id, Move::Restore);
    let branches = Branches { head: Head::Detached { commit: "c1".into() }, had: Vec::new() };
    hub.branches_known(&id, branches).await;
    assert!(hub.observations.keeps::<WorkspaceBranches>(&id), "said while it was being restored");
    asked.on(|_: &WorktreeThere| Some(Ok(false)));
    let mut feed = hub.subscribe_feed();

    hub.clone().recover_workspaces().await;

    assert!(!hub.observations.keeps::<WorkspaceBranches>(&id));
    let removed = std::iter::from_fn(|| feed.try_recv().ok()).any(|notice| {
        matches!(&*notice, HubNotice::ObservationRemoved { observation: ObservationKey::WorkspaceBranches { .. }, .. })
    });
    assert!(removed, "clients told");
}
