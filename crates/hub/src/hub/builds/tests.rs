use std::sync::Arc;

use protocol::model::WorkspaceId;
use protocol::prompt::Prompt;
use protocol::worker::GitStatus;
use test_worker::WorkerAnswer;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until};

use crate::hub::Hub;
use crate::hub::observations::WorkspaceWorkerBuild;
use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_stand_in_workers, sends};
use crate::hub::tests::terminal_in_w;

async fn assert_kept(hub: &Arc<Hub>, id: &WorkspaceId) {
    let link = hub.running_worker(id).expect("its worker");
    // Work can have the hub call the worker too, which isn't what keeps it here.
    waiting::task::wait("a call to the stand-in never ended", || link.calls_under_way() == 0).await;
    let workspace = hub.workspace(id).await.unwrap();

    assert!(!hub.stop_if_idle(&workspace, &link).await, "it was stopped");
    assert!(link.is_open());
}

#[tokio::test]
async fn a_worker_whose_workspace_has_a_chat_at_work_isnt_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    sends(&hub, &chat.id, Prompt::new("Make the build faster")).await;

    assert_kept(&hub, &workspace.id).await;
}

/// Its agent goes on to the next turn, as it would have without a restart.
#[tokio::test]
async fn an_idle_agent_keeps_a_worker_of_the_hubs_build() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("Make the build faster"), None).await;

    assert_kept(&hub, &workspace.id).await;
}

#[tokio::test]
async fn a_worker_with_a_terminal_open_isnt_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    hub.terminal_open(terminal_in_w("t")).await.unwrap();

    assert_kept(&hub, &"w".into()).await;
}

/// Checks halfway between looks: idle, at work, idle, then replaced at the fourth. A call to the worker is what's at
/// work, since recording anything would let paused time run on.
#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping until halfway between looks moves it there"
)]
async fn a_worker_of_another_build_is_replaced_once_two_looks_in_a_row_find_nothing_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let w = WorkspaceId::from("w");
    let worker = asked.worker(&w);
    worker.set_build(Some("0.9.0".into()));
    let link = hub.ensure_worker(&w).await.unwrap();
    assert!(hub.observations.keeps::<WorkspaceWorkerBuild>(&w), "which build it is, kept before the looks start");
    waiting::task::wait("what's read as a worker connects", || link.calls_under_way() == 0).await;

    tokio::time::pause();
    let (start, every) = (Instant::now(), hub.timers.look_every);
    let halfway_after = |look: u32| start + every * look + every / 2;
    sleep_until(halfway_after(1)).await;
    assert!(link.is_open(), "replaced after one look");
    let (finish, finished) = oneshot::channel();
    let finished = parking_lot::Mutex::new(Some(finished));
    worker.on(move |_: &GitStatus| finished.lock().take().map(WorkerAnswer::Hold));
    let calling = link.send(GitStatus { path: "/w".into(), archive_checkout: None }).unwrap();
    let calling = tokio::spawn(calling);
    sleep_until(halfway_after(2)).await;
    finish.send(()).unwrap();
    let _answered = calling.await.unwrap();
    sleep_until(halfway_after(3)).await;
    assert!(link.is_open(), "replaced after a look that found a call under way and one that didn't");
    sleep_until(halfway_after(4)).await;

    // Stopping it takes threads too, which a paused clock doesn't wait for.
    tokio::time::resume();
    waiting::task::for_signal("not replaced after two looks in a row that found nothing at work", link.closed()).await;
    assert!(hub.running_worker(&w).is_none());
    let forgotten = || !hub.observations.keeps::<WorkspaceWorkerBuild>(&w);
    waiting::task::wait("its build outlived it", forgotten).await;
    assert_eq!(asked.provider.workers_started(), 1, "the next is started once something needs it");
}
