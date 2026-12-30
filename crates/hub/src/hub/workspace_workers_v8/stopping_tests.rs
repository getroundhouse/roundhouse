//! A hub that stops for good ends every workspace's Worker 8, where one that restarts leaves them.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::model::{InstanceId, WorkspaceId};
use providers::{Provider as _, WorkerBuilds};
use tokio::sync::Barrier;
use tokio::task::JoinHandle;

use super::stand_in::{Stops, TestProvider};
use super::stuck_start_tests::{acquiring, given_up_on};
use super::tests::Started;
use crate::hub::Hub;
use crate::hub::tests::hub_provided_again_by;
use crate::incoming::Endpoint;
use crate::store::tests::another_workspace;

pub(super) fn stopping(hub: &Arc<Hub>) -> JoinHandle<()> {
    let hub = hub.clone();
    tokio::spawn(async move { hub.stop_all_workers().await })
}

/// Until the stop waits for whoever is starting the workspace's worker. The map, the start and this hold the gate too.
async fn waits_for_the_start(started: &Started) {
    let gate = started.hub.worker_gate(&started.workspace.id);
    waiting::task::until(waiting::LIMIT, "the stop to wait for the start", || Arc::strong_count(&gate) == 4).await;
}

#[tokio::test]
async fn a_stop_ends_every_worker_together() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let link = started.worker().await;
    for id in ["birch", "cedar"].map(WorkspaceId::from) {
        another_workspace(&started.hub.store, id.as_str());
        started.hub.store.workspace_ready(&id, &format!("/{id}"), &id.as_str().into(), "main").unwrap();
        started.hub.ensure_worker_v8(&id).await.unwrap();
    }
    *provider.ends_together.lock() = Some(Arc::new(Barrier::new(3)));

    waiting::task::for_signal("the hub to stop", started.hub.stop_all_workers()).await;

    let mut asked = provider.asked_to_stop();
    asked.sort();
    assert_eq!(asked.iter().map(|(_, connection)| *connection).collect::<Vec<_>>(), [1, 1, 1], "{asked:?}");
    assert_eq!(
        (provider.running(), provider.counts()),
        (0, (3, 6)),
        "each instance was cleared once as its worker started"
    );
    waiting::task::for_signal("the hub to close the connection", link.closed()).await;
    assert_eq!(started.refused().await, ErrorCode::Conflict);
}

#[tokio::test]
async fn a_worker_that_dialed_again_is_asked_on_its_new_connection_only() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let older = started.worker().await;
    provider.worker().dial().await;
    older.closed().await;
    let id = &started.workspace.id;
    waiting::task::until_ok_async(waiting::LIMIT, || started.hub.ensure_worker_v8(id)).await;

    started.hub.stop_all_workers().await;

    assert_eq!(provider.asked_to_stop(), [("w".into(), 2)]);
    assert_eq!(provider.running(), 0);
}

#[tokio::test]
async fn a_disconnected_worker_is_ended_unasked_and_its_replacement_isnt_asked_either() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let link = started.worker().await;
    provider.worker().hang_up();
    link.closed().await;

    started.hub.stop_all_workers().await;
    assert_eq!((provider.asked_to_stop(), provider.running()), (Vec::new(), 0));
    started.close().await;

    let next = Started::on(hub_provided_again_by(dir.path(), provider.clone())).await;
    let link = next.worker().await;
    assert!(next.answers(&link).await);
    assert_eq!((provider.asked_to_stop(), provider.running()), (Vec::new(), 1));
}

#[tokio::test]
async fn a_worker_that_doesnt_answer_is_ended_once_the_hub_has_waited_long_enough() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::graced(dir.path(), &provider, Duration::from_millis(100)).await;
    started.worker().await;
    provider.stop(Stops::Never);

    started.hub.stop_all_workers().await;

    assert_eq!((provider.asked_to_stop().len(), provider.running()), (1, 0));
}

#[tokio::test]
async fn a_stop_waits_for_a_worker_thats_starting_and_leaves_none() {
    for has_dialed in [false, true] {
        let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
        let started = Started::first(dir.path(), &provider).await;
        let (begun, go_on) = if has_dialed { provider.before_started.next() } else { provider.before_starting.next() };
        let start = acquiring(&started.hub, &started.workspace);
        begun.await.unwrap();

        let stop = stopping(&started.hub);
        waits_for_the_start(&started).await;
        assert!(!stop.is_finished());
        go_on.send(()).unwrap();
        stop.await.unwrap();

        assert_eq!(provider.running(), 0, "has_dialed: {has_dialed}");
        given_up_on(start).await;
    }
}

#[tokio::test]
async fn a_stop_ends_the_worker_of_a_start_whose_caller_left() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::graced(dir.path(), &provider, Duration::ZERO).await;
    provider.next_is_silent.store(true, Ordering::SeqCst);
    let (begun, _held) = provider.before_started.next();
    let start = acquiring(&started.hub, &started.workspace);
    begun.await.unwrap();
    start.abort();
    assert!(start.await.is_err_and(|e| e.is_cancelled()));
    assert_eq!(provider.running(), 1);

    started.hub.stop_all_workers().await;

    assert_eq!((provider.asked_to_stop(), provider.running()), (Vec::new(), 0));
}

#[tokio::test]
async fn a_start_that_never_ends_holds_up_a_stop_only_for_the_grace() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::graced(dir.path(), &provider, Duration::ZERO).await;
    let (begun, _held) = provider.before_starting.next();
    let start = acquiring(&started.hub, &started.workspace);
    begun.await.unwrap();

    waiting::task::for_signal("the hub to stop", started.hub.stop_all_workers()).await;

    given_up_on(start).await;
    assert_eq!(provider.running(), 0);
}

async fn dial_without_workspace(started: &Started, provider: &TestProvider) -> crate::hub::WorkerLinkV8 {
    let (hub, other) = (&started.hub, InstanceId::from("other"));
    hub.store.instance_creating(&other, &started.workspace.provider).unwrap();
    hub.store.instance_made(&other).unwrap();
    hub.incoming.ensure_listening(Endpoint::Loopback).await.unwrap();
    let ticket = hub.incoming.worker_ticket(&other, Endpoint::Loopback).await.unwrap();
    let builds = WorkerBuilds { files: Vec::new(), published: Vec::new() };
    provider.start(&other, &builds, &ticket).await.unwrap();
    hub.take_worker_v8(&other, waiting::LIMIT).await.expect("it dialed")
}

#[tokio::test]
async fn a_worker_with_no_workspace_is_disconnected_and_left_to_whatever_started_it() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let link = dial_without_workspace(&started, &provider).await;

    started.hub.stop_all_workers().await;

    waiting::task::for_signal("the hub to close the connection", link.closed()).await;
    assert_eq!((provider.asked_to_stop(), provider.running(), provider.counts()), (Vec::new(), 1, (1, 0)));
}

/// Nobody is left to take its link, and one left behind would keep the hub alive.
#[tokio::test]
async fn a_worker_that_finishes_dialing_once_its_hub_or_its_instance_is_going_is_disconnected() {
    for hub_goes in [false, true] {
        let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
        let started = Started::first(dir.path(), &provider).await;
        let link = dial_without_workspace(&started, &provider).await;
        let connection = link.connection();
        if hub_goes {
            started.hub.leave_workers().await;
        } else {
            started.hub.retire_worker_v8(link.instance());
        }

        started.hub.accept_worker_v8(link);

        waiting::task::wait("its link to be dropped", || connection.strong_count() == 0).await;
    }
}

#[tokio::test]
async fn a_worker_its_provider_couldnt_end_is_ended_before_the_next_starts() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    started.worker().await;
    provider.next_end_fails.store(true, Ordering::SeqCst);
    started.hub.close_worker(&started.workspace, provider.as_ref()).await;
    assert_eq!((provider.running(), provider.counts()), (1, (1, 2)));

    let next = started.worker().await;

    assert!(started.answers(&next).await);
    assert_eq!((provider.running(), provider.counts()), (1, (2, 3)));
}
