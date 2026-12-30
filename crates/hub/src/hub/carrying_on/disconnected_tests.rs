use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::Workspace;
use providers::WorkerLiveness;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::hub::stand_in_workers::{Asked as StandIns, hub_with_stand_in_workers};
use crate::hub::tests::hub_in;
use crate::hub::{Asked, Hub};
use crate::worker_link::dial_unless_gone;

/// `w`, disconnected with nothing waiting for its worker, so a test says what's heard of it.
async fn disconnected(dir: &std::path::Path) -> (Arc<Hub>, Arc<StandIns>, Workspace) {
    let (hub, asked) = hub_with_stand_in_workers(dir);
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    hub.disconnected.mark(&workspace.id, &workspace.instance_id);
    (hub, asked, workspace)
}

fn asks_for_the_worker(hub: &Arc<Hub>, workspace: &Workspace) -> JoinHandle<Result<(), ApiError>> {
    let (hub, id) = (hub.clone(), workspace.id.clone());
    tokio::spawn(async move { hub.ensure_worker(&id).await.map(drop) })
}

async fn looking_for(hub: &Hub, workspace: &Workspace, for_how_long: Duration) {
    let provider = hub.provider(&workspace.provider).unwrap();
    let (within, until) = (Duration::from_secs(5), Instant::now() + for_how_long);
    while Instant::now() < until {
        let dialed = hub.take_worker_v8(&workspace.instance_id, within);
        let dialed = dial_unless_gone(hub, provider.as_ref(), &workspace.instance_id, within, dialed).await;
        assert!(matches!(dialed, Ok(None)), "nothing dialed, and nothing said it was gone");
    }
}

#[tokio::test]
async fn a_worker_stays_disconnected_for_the_stopping_hub_after_the_wait_ends() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    hub.disconnected.mark(&workspace.id, &workspace.instance_id);

    hub.shutting_down.store(true, Ordering::SeqCst);
    hub.clone().wait_for_worker(workspace.clone()).await;

    assert!(hub.is_disconnected(&workspace.id));
}

#[tokio::test(start_paused = true)]
async fn a_provider_is_asked_less_often_the_longer_a_worker_has_been_disconnected_however_often_the_wait_looks() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked, workspace) = disconnected(dir.path()).await;
    asked.provider.say_workers_are(WorkerLiveness::Running);

    looking_for(&hub, &workspace, Duration::from_hours(1)).await;

    let asks = asked.provider.state_asks();
    assert!((100..=200).contains(&asks), "{asks} asks in an hour");
}

#[tokio::test(start_paused = true)]
async fn a_provider_that_cant_say_is_asked_once_however_often_the_wait_looks() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked, workspace) = disconnected(dir.path()).await;

    looking_for(&hub, &workspace, Duration::from_mins(10)).await;

    assert_eq!(asked.provider.state_asks(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_request_for_a_worker_waits_for_its_provider_to_say_whether_it_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked, workspace) = disconnected(dir.path()).await;
    let asking = asks_for_the_worker(&hub, &workspace);

    waiting::task::for_what_mustnt_happen(Duration::from_secs(1)).await;
    assert!(!asking.is_finished(), "refused before its provider had been asked");
    // Paused, the clock can run ahead of a start.
    tokio::time::resume();
    // Found gone, and recovered.
    hub.disconnected.clear(&workspace.id);

    asking.await.unwrap().unwrap();
    assert_eq!(asked.provider.workers_started(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_request_for_a_worker_that_isnt_said_to_be_gone_is_refused_once_that_is_known_or_isnt_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked, workspace) = disconnected(dir.path()).await;

    let not_in_time = asks_for_the_worker(&hub, &workspace).await.unwrap().unwrap_err().code;
    let asking = asks_for_the_worker(&hub, &workspace);
    waiting::task::for_what_mustnt_happen(Duration::from_secs(1)).await;
    assert!(!asking.is_finished(), "refused before its provider had answered");
    hub.disconnected.asked(&workspace.instance_id, Asked::Said);
    let known = asking.await.unwrap().unwrap_err().code;

    assert_eq!((not_in_time, known), (ErrorCode::Unavailable, ErrorCode::Unavailable));
    assert_eq!(asked.provider.workers_started(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_request_waiting_for_its_turn_as_the_connection_drops_is_refused_when_it_gets_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let workspace = hub.workspace(&"w".into()).await.unwrap();
    let gate = hub.worker_gate(&workspace.id);
    let held = gate.lock().await;
    let asking = asks_for_the_worker(&hub, &workspace);
    waiting::task::for_what_mustnt_happen(Duration::from_secs(1)).await;

    hub.disconnected.mark(&workspace.id, &workspace.instance_id);
    drop(held);

    let refused = asking.await.unwrap().unwrap_err();
    assert!(refused.message.contains("waited for"), "it tried to start a worker: {}", refused.message);
    assert_eq!(asked.provider.workers_started(), 0);
}
