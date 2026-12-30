//! A start that's still going once the grace of a stop is over.

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::Workspace;
use providers::Provider;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::stand_in::TestProvider;
use super::tests::Started;
use crate::hub::tests::hub_provided_again_by;
use crate::hub::worker_links_v8::InstanceWorker;
use crate::hub::{Hub, WorkerLinkV8};
use crate::provider_set::ProviderSet;
use crate::store::WorkspacePlacement;

pub(super) type Acquiring = JoinHandle<Result<Arc<WorkerLinkV8>, ApiError>>;

pub(super) fn acquiring(hub: &Arc<Hub>, workspace: &Workspace) -> Acquiring {
    let (hub, id) = (hub.clone(), workspace.id.clone());
    tokio::spawn(async move { hub.ensure_worker_v8(&id).await })
}

pub(super) async fn given_up_on(acquiring: Acquiring) {
    assert!(waiting::task::for_signal("the start to be given up on", acquiring).await.unwrap().is_err());
}

/// Another of the hub's workspaces, on a provider whose program runs its workers.
pub(super) fn also_on(hub: &Hub, machines: Arc<dyn Provider>) -> Workspace {
    let workspace = Workspace {
        provider: "machines".into(),
        path: Some("/birch".into()),
        ..protocol::fixtures::workspace("birch")
    };
    hub.store.register_providers(&["machines"]).unwrap();
    hub.store.insert_workspace(&workspace, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    hub.store.workspace_ready(&workspace.id, "/birch", &"birch".into(), "main").unwrap();
    let local = hub.provider(&"local".into()).unwrap();
    *hub.providers.write() = Arc::new(ProviderSet::from_providers(local, vec![(machines, None)]));
    workspace
}

/// As a hub that's stopping has it, while the hub goes on.
fn last(hub: &Hub, workspace: &Workspace) -> InstanceWorker {
    hub.worker_v8.remove(&workspace.instance_id).unwrap()
}

#[tokio::test]
async fn a_stop_ends_the_worker_of_a_start_still_going_after_the_grace() {
    for never_dials in [false, true] {
        let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
        let Started { hub, workspace, .. } = &Started::graced(dir.path(), &provider, Duration::ZERO).await;
        provider.next_is_silent.store(never_dials, Ordering::SeqCst);
        let (begun, _held) = provider.before_started.next();
        let starting = acquiring(hub, workspace);
        begun.await.unwrap();
        assert_eq!((provider.running(), provider.counts()), (1, (1, 1)), "the instance was cleared before the start");
        let behind_it = acquiring(hub, workspace);
        let gate = hub.worker_gate(&workspace.id);
        // The map, the start and this hold it too.
        waiting::task::until(waiting::LIMIT, "a second to wait for the start", || Arc::strong_count(&gate) == 4).await;

        waiting::task::for_signal("the hub to stop", hub.stop_all_workers()).await;

        assert_eq!((provider.running(), provider.counts()), (0, (1, 2)), "never_dials: {never_dials}");
        given_up_on(starting).await;
        given_up_on(behind_it).await;
        assert_eq!(provider.counts(), (1, 2), "only the stop ended anything");
    }
}

#[tokio::test]
async fn a_start_a_stopped_hub_was_making_cant_end_the_next_hubs_worker() {
    // One still clearing the instance would end whatever is there once it goes on.
    for (clearing, never_dials) in [(true, false), (false, false), (false, true)] {
        let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
        let started = Started::graced(dir.path(), &provider, Duration::ZERO).await;
        provider.next_is_silent.store(never_dials, Ordering::SeqCst);
        let (begun, held) = if clearing { provider.before_ending.next() } else { provider.before_started.next() };
        let starting = acquiring(&started.hub, &started.workspace);
        begun.await.unwrap();
        waiting::task::for_signal("the hub to stop", started.hub.stop_all_workers()).await;
        started.close().await;
        provider.next_is_silent.store(false, Ordering::SeqCst);

        let next = Started::on(hub_provided_again_by(dir.path(), provider.clone())).await;
        let link = next.worker().await;
        drop(held);
        given_up_on(starting).await;

        assert_eq!(provider.running(), 1, "clearing: {clearing}, never_dials: {never_dials}");
        assert!(next.answers(&link).await);
        assert_eq!(next.hub.store.instances_with_dialing_workers().unwrap(), ["w".into()]);
    }
}

/// What a start is waiting for its provider to do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Clearing,
    Starting,
    /// The worker never dialed.
    ClearingAgain,
}

/// It goes on with what it was asked after the hub drops that, and nothing says it can be asked to end a worker
/// meanwhile. The start of another workspace, which the same stop gives up on, says nothing of it.
#[tokio::test]
async fn a_stop_leaves_an_instance_a_providers_program_may_still_be_at_work_on() {
    use Asked::{Clearing, ClearingAgain, Starting};
    let cases = [(Clearing, (0, 1)), (Starting, (1, 1)), (ClearingAgain, (1, 2))];
    for (asked, counts) in cases {
        for caller_leaves in [false, true] {
            let (dir, local, machines) =
                (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default(), TestProvider::relayed());
            let Started { hub, workspace, .. } = &Started::graced(dir.path(), &local, Duration::ZERO).await;
            machines.next_is_silent.store(asked == ClearingAgain, Ordering::SeqCst);
            let (local_begun, _local_held) = local.before_started.next();
            let clearing = (asked == Clearing).then(|| machines.before_ending.next());
            let (started, held) = machines.before_started.next();
            let starting = [acquiring(hub, workspace), acquiring(hub, &also_on(hub, machines.clone()))];
            local_begun.await.unwrap();
            let _held = if let Some((begun, held)) = clearing {
                begun.await.unwrap();
                held
            } else {
                started.await.unwrap();
                if asked == ClearingAgain {
                    let (begun, held_again) = machines.before_ending.next();
                    drop(held);
                    begun.await.unwrap();
                    held_again
                } else {
                    held
                }
            };
            if caller_leaves {
                starting[1].abort();
            }

            waiting::task::for_signal("the hub to stop", hub.stop_all_workers()).await;

            assert_eq!(machines.counts(), counts, "{asked:?}, caller_leaves: {caller_leaves}");
            assert_eq!((local.running(), local.counts()), (0, (1, 2)));
            for starting in starting {
                let started = waiting::task::for_signal("the start to be given up on", starting).await;
                assert!(!matches!(started, Ok(Ok(_))));
            }
        }
    }
}

#[tokio::test]
async fn giving_up_on_a_workspaces_start_leaves_another_workspaces_to_finish() {
    let (dir, local, machines) =
        (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default(), TestProvider::relayed());
    let Started { hub, workspace, .. } = &Started::first(dir.path(), &local).await;
    let other = also_on(hub, machines.clone());
    let (begun, _held) = local.before_started.next();
    let (other_begun, other_held) = machines.before_started.next();
    let (starting, others_start) = (acquiring(hub, workspace), acquiring(hub, &other));
    begun.await.unwrap();
    other_begun.await.unwrap();

    hub.stop_worker_v8(workspace, last(hub, workspace), Instant::now()).await;

    given_up_on(starting).await;
    assert_eq!((local.running(), local.counts()), (0, (1, 2)));
    drop(other_held);
    let link = waiting::task::for_signal("the other start to finish", others_start).await.unwrap().ok().unwrap();
    assert!(link.connected().is_ok());
    hub.stop_all_workers().await;
    assert_eq!((machines.running(), machines.counts()), (0, (1, 2)), "its start was answered, so it's ended");
}

/// It runs on tokio's paused clock.
#[tokio::test(start_paused = true)]
async fn a_start_has_the_whole_grace_before_its_given_up_on() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let Started { hub, workspace, .. } = &Started::first(dir.path(), &provider).await;
    let (began, grace) = (Instant::now(), hub.timers.shutdown_grace);
    let gate = hub.worker_gate(&workspace.id);
    let held = gate.lock().await;
    let (_start, given_up) = hub.worker_v8.begin(&workspace.instance_id).unwrap();
    let start = async {
        given_up.await.unwrap();
        drop(held);
        began.elapsed() >= grace
    };

    let (had_it, ()) = tokio::join!(start, hub.stop_worker_v8(workspace, last(hub, workspace), began + grace));

    assert!(had_it);
    assert_eq!(provider.counts(), (0, 1), "the stop then has the gate");
}

/// It runs on tokio's paused clock.
#[tokio::test(start_paused = true)]
async fn whatever_else_has_a_workspaces_gate_can_let_go_late_but_doesnt_hold_up_a_stop_for_good() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let Started { hub, workspace, .. } = &Started::first(dir.path(), &provider).await;
    let gate = hub.worker_gate(&workspace.id);
    let stop = |last| tokio::time::timeout(waiting::LIMIT, hub.stop_worker_v8(workspace, last, Instant::now()));

    let held = gate.lock().await;
    let lets_go_late = async {
        let _ = tokio::time::timeout(Duration::from_secs(1), pending::<()>()).await;
        drop(held);
    };
    let (stopped, ()) = tokio::join!(stop(InstanceWorker::default()), lets_go_late);
    stopped.expect("it went on waiting");
    assert_eq!(provider.counts(), (0, 1), "the stop then had the gate");

    let held = gate.lock().await;
    let (_start, given_up) = hub.worker_v8.begin(&workspace.instance_id).unwrap();
    let next_for_it = async {
        let _held = gate.lock().await;
        pending::<()>().await;
    };
    let start = async {
        given_up.await.unwrap();
        drop(held);
        pending::<()>().await;
    };
    tokio::select! {
        biased;
        () = next_for_it => {}
        () = start => {}
        stopped = stop(last(hub, workspace)) => stopped.expect("it went on waiting for what came first"),
    }

    assert_eq!(provider.counts(), (0, 1), "the instance may be in use");
}
