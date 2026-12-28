//! Nothing here ever serves clients, so whatever a hub does with a Worker 7 it does as it could while recovering.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::model::{Workspace, WorkspaceId};
use protocol::worker::WorktreeThere;
use tokio::task::JoinSet;

use super::stand_in::Sevens;
use crate::hub::tests::{described, hub_provided_by};
use crate::hub::{Hub, WorkerLinkV7};
use crate::incoming::Incoming;
use crate::scheduling::Timing;
use crate::store::Schedule;
use crate::timers::Timers;

pub(super) struct Started {
    pub(super) hub: Arc<Hub>,
    pub(super) workspace: Workspace,
    _admitting: JoinSet<()>,
}

impl Started {
    pub(super) async fn on(hub: Hub) -> Self {
        let hub = Arc::new(hub);
        let Incoming::Network(endpoints) = &hub.incoming else { panic!("expected network endpoints") };
        let mut admitting = JoinSet::new();
        admitting.spawn(endpoints.admit_workers_v7(hub.clone()).unwrap());
        let workspace = hub.workspace(&"w".into()).await.unwrap();
        Self { hub, workspace, _admitting: admitting }
    }

    pub(super) async fn first(dir: &Path, sevens: &Arc<Sevens>) -> Self {
        Self::graced(dir, sevens, Timers::DEFAULT.shutdown_grace).await
    }

    pub(super) async fn graced(dir: &Path, sevens: &Arc<Sevens>, shutdown_grace: Duration) -> Self {
        let mut hub = Self::ready(dir, sevens);
        hub.timers.shutdown_grace = shutdown_grace;
        Self::on(hub).await
    }

    fn ready(dir: &Path, sevens: &Arc<Sevens>) -> Hub {
        let hub = hub_provided_by(dir, sevens.clone(), vec![described()]);
        hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        hub
    }

    /// Leaves its worker for the next hub, as a restart does.
    pub(super) async fn leave(self) {
        self.hub.leave_workers().await;
        self.close().await;
    }

    pub(super) async fn close(self) {
        let Incoming::Network(endpoints) = &self.hub.incoming else { panic!("expected network endpoints") };
        endpoints.close().await;
    }

    pub(super) async fn worker(&self) -> Arc<WorkerLinkV7> {
        self.hub.ensure_worker_v7(&self.workspace.id).await.unwrap()
    }

    pub(super) async fn refused(&self) -> ErrorCode {
        self.hub.ensure_worker_v7(&self.workspace.id).await.err().expect("it was given a worker").code
    }

    /// Whether the worker at the other end of `link` answers.
    pub(super) async fn answers(&self, link: &WorkerLinkV7) -> bool {
        let path = self.workspace.path.clone().unwrap();
        link.call(WorktreeThere { path }).await == Ok(true)
    }
}

#[tokio::test]
async fn a_saved_prompt_starts_a_worker_without_another_call_from_a_client() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;
    let prompt = hub_scheduling::testing::submission("waiting", Timing::Now);
    started.hub.store.submit_prompt(&mut Schedule::new("s".into()), &prompt).unwrap();
    let (starting, held) = sevens.before_starting.next();

    started.hub.clone().open_unfinished_chats().await;
    waiting::task::for_signal("the saved prompt to start a worker", starting).await.unwrap();
    drop(held);
    let link = started.worker().await;
    assert!(started.answers(&link).await);
    assert_eq!(sevens.counts(), (1, 1));
}

#[tokio::test]
async fn callers_at_once_share_one_worker_7() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;

    let (one, other) = tokio::join!(started.worker(), started.worker());

    assert!(Arc::ptr_eq(&one, &other));
    assert!(started.answers(&one).await);
    assert_eq!(sevens.counts(), (1, 1), "the instance was cleared once before its one start");
}

#[tokio::test]
async fn a_worker_7_that_isnt_connected_is_waited_for_and_its_dropped_link_isnt_used_again() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let mut hub = Started::ready(dir.path(), &sevens);
    // Only this test needs the dial to time out. Elsewhere the provider must have time to answer.
    hub.timers.before_serving = Duration::ZERO;
    let started = Started::on(hub).await;
    let dropped = started.worker().await;
    let id: &WorkspaceId = &started.workspace.id;
    let worker = sevens.worker();
    worker.hang_up();
    dropped.closed().await;

    assert_eq!(started.refused().await, ErrorCode::Unavailable);
    let left = started.hub.worker_v7_left_running(id).await;
    assert_eq!(left.err().map(|e| e.code), Some(ErrorCode::Unavailable));
    assert_eq!(sevens.counts(), (1, 1), "it was replaced or ended");

    worker.dial().await;
    let link = waiting::task::until_ok_async(waiting::LIMIT, || started.hub.ensure_worker_v7(id)).await;

    assert!(!Arc::ptr_eq(&dropped, &link));
    assert!(!started.answers(&dropped).await);
    assert!(started.answers(&link).await);
    assert_eq!(sevens.counts(), (1, 1));
}

#[tokio::test]
async fn a_worker_7_is_replaced_only_once_its_provider_says_it_has_gone() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;
    let dead = started.worker().await;
    sevens.worker().hang_up();
    dead.closed().await;
    sevens.worker_dies();

    let left = started.hub.worker_v7_left_running(&started.workspace.id).await.unwrap();
    assert!(left.is_none());
    assert_eq!(sevens.counts().0, 1, "asking what was left started a worker");
    let replacement = started.worker().await;

    assert!(started.answers(&replacement).await);
    assert_eq!(sevens.counts().0, 2);
}

#[tokio::test]
async fn a_worker_7_that_never_dials_is_ended() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;
    sevens.next_is_silent.store(true, Ordering::SeqCst);

    assert_eq!(started.refused().await, ErrorCode::Worker);
    assert_eq!(sevens.counts(), (1, 2), "it was left running");

    let link = started.worker().await;
    assert!(started.answers(&link).await);
}

#[tokio::test]
async fn a_hub_that_has_left_its_worker_7_gives_out_no_link_and_goes() {
    let (dir, sevens) = (tempfile::tempdir().unwrap(), Arc::<Sevens>::default());
    let started = Started::first(dir.path(), &sevens).await;
    drop(started.worker().await);
    started.hub.leave_workers().await;

    assert_eq!(started.refused().await, ErrorCode::Conflict);
    assert_eq!(sevens.counts(), (1, 1), "leaving ended it");

    let hub = Arc::downgrade(&started.hub);
    drop(started);
    waiting::task::until(waiting::LIMIT, "the hub to go", || hub.upgrade().is_none()).await;
}
