//! Callers that go while a worker is being started, as a chat's does when the chat ends, and a hub that goes.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::stand_in::TestProvider;
use super::stuck_start_tests::{acquiring, also_on, given_up_on};
use super::tests::Started;
use crate::hub::tests::{hub_provided_again_by, terminal_in_w};
use crate::provider_link::tests::provider_serving;
use crate::timers::Timers;

/// The provider's program goes on with what it was asked for a caller that has gone.
#[tokio::test]
async fn the_next_caller_shares_the_worker_being_started_for_one_that_left() {
    for clearing in [true, false] {
        let (dir, machines) = (tempfile::tempdir().unwrap(), TestProvider::relayed());
        let Started { hub, .. } = &Started::first(dir.path(), &Arc::default()).await;
        let workspace = &also_on(hub, provider_serving("machines", machines.clone()));
        let (begun, held) = if clearing { machines.before_ending.next() } else { machines.before_starting.next() };
        let leaves = acquiring(hub, workspace);
        begun.await.unwrap();
        leaves.abort();
        assert!(waiting::task::for_signal("the caller to go", leaves).await.is_err_and(|e| e.is_cancelled()));

        let next = acquiring(hub, workspace);
        let gate = hub.worker_gate(&workspace.id);
        // The map, the start and this hold it too.
        let waits = || next.is_finished() || Arc::strong_count(&gate) == 4;
        waiting::task::until(waiting::LIMIT, "the next caller to wait for the start", waits).await;
        drop(held);
        let link = waiting::task::for_signal("the next caller's worker", next).await.unwrap().ok().unwrap();

        assert_eq!((machines.running(), machines.counts()), (1, (1, 1)), "clearing: {clearing}");
        assert!(link.connected().is_ok());
    }
}

#[tokio::test]
async fn a_start_under_way_as_the_hub_restarts_doesnt_end_the_worker_left_for_the_next_hub() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let Started { hub, workspace, .. } = &Started::first(dir.path(), &provider).await;
    provider.next_is_silent.store(true, Ordering::SeqCst);
    let (begun, held) = provider.before_started.next();
    let starting = acquiring(hub, workspace);
    begun.await.unwrap();

    hub.leave_workers().await;
    drop(held);
    given_up_on(starting).await;

    assert_eq!((provider.running(), provider.counts()), (1, (1, 1)));
}

/// Another thread can finish the start after the hub refuses dials but before it tells the start to give up.
#[tokio::test]
async fn refusing_a_dial_on_restart_leaves_the_worker_for_the_next_hub() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let Started { hub, workspace, .. } = &Started::first(dir.path(), &provider).await;
    let (begun, held) = provider.before_started.next();
    let starting = acquiring(hub, workspace);
    begun.await.unwrap();

    hub.shutting_down.store(true, Ordering::SeqCst);
    hub.incoming.refuse_more();
    let leaving = hub.worker_v8.refuse();
    drop(held);
    given_up_on(starting).await;
    for last in leaving.into_values() {
        last.start().give_up();
    }

    assert_eq!((provider.running(), provider.counts()), (1, (1, 1)));
}

/// So a restart doesn't keep a worker running for every workspace.
#[tokio::test]
async fn a_worker_the_last_hub_left_is_stopped_once_nothing_needs_it_and_the_next_stays() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let first = Started::first(dir.path(), &provider).await;
    first.worker().await;
    first.leave().await;
    let mut hub = hub_provided_again_by(dir.path(), provider.clone());
    hub.timers.before_serving = waiting::LIMIT;
    hub.timers.look_every = Timers::FOR_TESTS.look_every;
    let next = Started::on(hub).await;
    let listening = next.hub.listen_for_workers();
    waiting::task::for_signal("the hub to listen for the worker", listening).await;
    provider.worker().dial_the_hub_in(dir.path()).await;

    let left = next.worker().await;
    assert!(!next.hub.worker_v8.started_here(&next.workspace.instance_id));
    waiting::task::for_signal("the worker to be stopped", left.closed()).await;

    let started = next.worker().await;
    assert!(next.answers(&started).await);
    assert!(next.hub.worker_v8.started_here(&next.workspace.instance_id), "it would be stopped too");
    assert_eq!((provider.running(), provider.counts().0), (1, 2));
}

#[tokio::test]
async fn a_restart_keeps_the_terminal_in_the_first_list_even_if_the_worker_dials_twice() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let first = Started::first(dir.path(), &provider).await;
    let opened = first.hub.terminal_open(terminal_in_w("t")).await.unwrap();
    first.leave().await;
    let next = Started::on(hub_provided_again_by(dir.path(), provider.clone())).await;
    let hub = &next.hub;
    hub.listen_for_workers().await;
    let worker = provider.worker();
    worker.dial_the_hub_in(dir.path()).await;
    let (listing, _held) = provider.services.hold_terminal_list();
    let left = crate::hub::LeftAtWork::read(&hub.store).unwrap();
    let starting = hub.clone();
    let recovery = tokio::spawn(async move { starting.carry_on(left).await });

    waiting::task::for_signal("the first connection to ask for terminals", listing).await.unwrap();
    let link = hub.running_worker(&next.workspace.id).unwrap();
    worker.hang_up();
    waiting::task::for_signal("the first connection to end", link.closed()).await;
    worker.dial().await;

    waiting::task::for_signal("the hub to start serving", recovery).await.unwrap();
    let listed = hub.workspace_terminals(&next.workspace.id);
    assert_eq!(listed.iter().map(|t| &t.id).collect::<Vec<_>>(), [&opened.id]);
    assert_eq!(provider.counts(), (1, 1));
}
