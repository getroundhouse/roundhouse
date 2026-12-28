use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SetupAttempt, SetupStatus, Workspace, WorkspaceId};
use protocol::worker::setup::{SetupOutcome, SetupWorkspace};
use protocol::worker::{RemoveWorkspace, RestoreWorkspace};
use test_worker::WorkerAnswer;
use tokio::sync::oneshot;

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_stand_in_workers};

type Script = oneshot::Sender<Result<SetupOutcome, ApiError>>;

/// Its next setup script runs until the sender says how it ended, or it's skipped.
async fn setting_up(hub: &Arc<Hub>, asked: &Asked) -> (Script, WorkspaceId, SetupAttempt) {
    let id = WorkspaceId::from("w");
    let (end, ended) = oneshot::channel();
    let ended = Mutex::new(Some(ended));
    asked.worker(&id).on(move |_: &SetupWorkspace| Some(WorkerAnswer::Later(ended.lock().take()?)));
    let before = asked.requests::<SetupWorkspace>().len();
    hub.workspace_rerun_setup(id.clone()).await.unwrap();
    waiting::task::wait("the script to run", || asked.requests::<SetupWorkspace>().len() > before).await;
    let attempt = hub.workspace_lifecycle(&id).await.unwrap().view().borrow().setup_attempt();
    (end, id, attempt.expect("the attempt under way"))
}

async fn once_set_up(hub: &Arc<Hub>, id: &WorkspaceId) -> Workspace {
    hub.setups_finished().await;
    hub.workspace(id).await.unwrap()
}

#[tokio::test]
async fn setup_is_refused_while_it_runs_and_can_run_again_once_it_has_failed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (end, id, _) = setting_up(&hub, &asked).await;

    let refused = hub.workspace_rerun_setup(id.clone()).await.map_err(|e| e.code);
    end.send(Ok(SetupOutcome::Exited(7))).unwrap();
    let failed = once_set_up(&hub, &id).await;
    hub.workspace_rerun_setup(id.clone()).await.unwrap();

    assert_eq!(refused.err(), Some(ErrorCode::Conflict));
    assert_eq!(failed.setup, SetupStatus::Failed { code: Some(7) });
    assert_eq!(once_set_up(&hub, &id).await.setup, SetupStatus::Succeeded);
}

#[tokio::test]
async fn skipping_setup_stops_its_script() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_script, id, shown) = setting_up(&hub, &asked).await;

    hub.skip_setup(&id, shown).await.unwrap();

    assert_eq!(once_set_up(&hub, &id).await.setup, SetupStatus::Failed { code: None });
    assert_eq!(asked.requests::<SetupWorkspace>().len(), 1);
}

/// Its script may still be running, so nothing that waits for it can go ahead yet.
#[tokio::test]
async fn setup_skipped_while_its_worker_is_out_of_reach_ends_only_once_the_worker_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_script, id, shown) = setting_up(&hub, &asked).await;
    let worker = asked.worker(&id);
    worker.hang_up();
    waiting::task::wait("the connection to end", || hub.running_worker(&id).is_none()).await;
    tokio::time::pause();

    hub.skip_setup(&id, shown).await.unwrap();
    tokio::time::advance(Duration::from_mins(1)).await;
    let meanwhile = hub.workspace(&id).await.unwrap().setup;
    worker.dial_again().await;

    assert_eq!(meanwhile, SetupStatus::Running);
    assert_eq!(once_set_up(&hub, &id).await.setup, SetupStatus::Failed { code: None });
    assert_eq!(asked.requests::<SetupWorkspace>().len(), 1);
}

#[tokio::test]
async fn a_restart_goes_only_once_a_setup_script_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (end, id, _) = setting_up(&hub, &asked).await;

    hub.request_restart();
    tokio::select! {
        biased;
        () = hub.shutdown.notified() => panic!("it went while the script ran"),
        () = waiting::task::wait("the restart to wait", || hub.restart_waits.load(Ordering::SeqCst) > 0) => {}
    }
    end.send(Ok(SetupOutcome::Exited(0))).unwrap();

    waiting::task::for_signal("the hub to go", hub.shutdown.notified()).await;
    assert!(hub.restarting());
    assert_eq!(hub.workspace(&id).await.unwrap().setup, SetupStatus::Succeeded);
}

#[tokio::test]
async fn a_restart_leaves_a_setup_whose_worker_is_out_of_reach_to_the_next_hub() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_script, id, _) = setting_up(&hub, &asked).await;
    asked.worker(&id).hang_up();
    waiting::task::wait("the worker to be out of reach", || hub.is_disconnected(&id)).await;

    hub.request_restart();

    waiting::task::for_signal("the hub to go", hub.shutdown.notified()).await;
    assert_eq!(hub.workspace(&id).await.unwrap().setup, SetupStatus::Running);
}

#[tokio::test]
async fn skipping_a_setup_that_has_ended_leaves_the_next_one_running() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (first, id, shown) = setting_up(&hub, &asked).await;
    first.send(Ok(SetupOutcome::Exited(1))).unwrap();
    hub.setups_finished().await;
    let (next, ..) = setting_up(&hub, &asked).await;

    hub.skip_setup(&id, shown).await.unwrap();
    next.send(Ok(SetupOutcome::Exited(0))).unwrap();

    assert_eq!(once_set_up(&hub, &id).await.setup, SetupStatus::Succeeded);
}

#[tokio::test]
async fn restoring_runs_setup_again_once_the_worktree_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let made = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    hub.setups_finished().await;

    hub.workspace_archive(made.id.clone(), false).await.unwrap();
    assert_eq!((asked.requests::<RemoveWorkspace>().len(), asked.requests::<SetupWorkspace>().len()), (1, 1));
    hub.workspace_restore(made.id.clone()).await.unwrap();

    assert_eq!(once_set_up(&hub, &made.id).await.setup, SetupStatus::Succeeded);
    assert_eq!((asked.requests::<RestoreWorkspace>().len(), asked.requests::<SetupWorkspace>().len()), (1, 2));
}
