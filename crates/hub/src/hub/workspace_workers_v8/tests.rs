//! Nothing here ever serves clients, so whatever a hub does with a Worker 8 it does as it could while recovering.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::client::chat_controls::{ChatControlsClient, Hold, Waiting};
use protocol::model::{Workspace, WorkspaceId};
use protocol::worker::WorktreeThere;
use tokio::task::JoinSet;

use super::stand_in::TestProvider;
use crate::hub::tests::{described, hub_provided_by, until_chat};
use crate::hub::{Hub, WorkerLinkV8};
use crate::incoming::Incoming;
use crate::lifecycle::Input;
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
        let Incoming::Network { endpoints, .. } = &hub.incoming else { panic!("expected network endpoints") };
        let mut admitting = JoinSet::new();
        admitting.spawn(endpoints.admit_workers_v8(hub.clone()).unwrap());
        let workspace = hub.workspace(&"w".into()).await.unwrap();
        Self { hub, workspace, _admitting: admitting }
    }

    pub(super) async fn first(dir: &Path, provider: &Arc<TestProvider>) -> Self {
        Self::graced(dir, provider, Timers::DEFAULT.shutdown_grace).await
    }

    pub(super) async fn graced(dir: &Path, provider: &Arc<TestProvider>, shutdown_grace: Duration) -> Self {
        let mut hub = Self::ready(dir, provider);
        hub.timers.shutdown_grace = shutdown_grace;
        Self::on(hub).await
    }

    fn ready(dir: &Path, provider: &Arc<TestProvider>) -> Hub {
        let hub = hub_provided_by(dir, provider.clone(), vec![described()]);
        hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        hub
    }

    /// Leaves its worker for the next hub, as a restart does.
    pub(super) async fn leave(self) {
        self.hub.leave_workers().await;
        self.close().await;
    }

    pub(super) async fn close(self) {
        let Incoming::Network { endpoints, .. } = &self.hub.incoming else { panic!("expected network endpoints") };
        endpoints.close().await;
    }

    pub(super) async fn worker(&self) -> Arc<WorkerLinkV8> {
        self.hub.ensure_worker_v8(&self.workspace.id).await.unwrap()
    }

    pub(super) async fn refused(&self) -> ErrorCode {
        self.hub.ensure_worker_v8(&self.workspace.id).await.err().expect("it was given a worker").code
    }

    /// Whether the worker at the other end of `link` answers.
    pub(super) async fn answers(&self, link: &WorkerLinkV8) -> bool {
        let path = self.workspace.path.clone().unwrap();
        link.call(WorktreeThere { path }).await == Ok(true)
    }
}

#[tokio::test]
async fn a_saved_prompt_starts_a_worker_without_another_call_from_a_client() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let prompt = hub_scheduling::testing::submission("waiting", Timing::Now);
    started.hub.store.submit_prompt(&mut Schedule::new("s".into()), &prompt).unwrap();
    let (starting, held) = provider.before_starting.next();

    started.hub.clone().open_unfinished_chats().await;
    waiting::task::for_signal("the saved prompt to start a worker", starting).await.unwrap();
    drop(held);
    let link = started.worker().await;
    assert!(started.answers(&link).await);
    assert_eq!(provider.counts(), (1, 1));
}

#[tokio::test]
async fn a_hold_reaches_a_controls_reader_while_the_prompt_still_waits_for_a_worker() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let prompt = hub_scheduling::testing::submission("waiting", Timing::Now);
    started.hub.store.submit_prompt(&mut Schedule::new("s".into()), &prompt).unwrap();
    let (starting, _held) = provider.before_starting.next();
    started.hub.clone().open_unfinished_chats().await;
    waiting::task::for_signal("the saved prompt to start a worker", starting).await.unwrap();
    let api = ChatControlsClient::new(started.hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut controls = api.state("s".into()).watch().await.unwrap();
    assert_eq!(controls.initial.delivery.waiting, Some(Waiting::Connection));

    let workspace = started.hub.workspace_lifecycle(&started.workspace.id).await.unwrap();
    workspace.apply(Input::Archive).await.unwrap().unwrap();
    until_chat(&mut controls, |chat| chat.delivery.waiting == Some(Waiting::Held(Hold::WorkspaceUnavailable))).await;
}

#[tokio::test]
async fn callers_at_once_share_one_worker() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;

    let (one, other) = tokio::join!(started.worker(), started.worker());

    assert!(Arc::ptr_eq(&one, &other));
    assert!(started.answers(&one).await);
    assert_eq!(provider.counts(), (1, 1), "the instance was cleared once before its one start");
}

#[tokio::test]
async fn a_worker_that_isnt_connected_is_waited_for_and_its_dropped_link_isnt_used_again() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let mut hub = Started::ready(dir.path(), &provider);
    // Only this test needs the dial to time out. Elsewhere the provider must have time to answer.
    hub.timers.before_serving = Duration::ZERO;
    let started = Started::on(hub).await;
    let dropped = started.worker().await;
    let id: &WorkspaceId = &started.workspace.id;
    let worker = provider.worker();
    worker.hang_up();
    dropped.closed().await;

    assert_eq!(started.refused().await, ErrorCode::Unavailable);
    let left = started.hub.worker_v8_left_running(id).await;
    assert_eq!(left.err().map(|e| e.code), Some(ErrorCode::Unavailable));
    assert_eq!(provider.counts(), (1, 1), "it was replaced or ended");

    worker.dial().await;
    let link = waiting::task::until_ok_async(waiting::LIMIT, || started.hub.ensure_worker_v8(id)).await;

    assert!(!Arc::ptr_eq(&dropped, &link));
    assert!(!started.answers(&dropped).await);
    assert!(started.answers(&link).await);
    assert_eq!(provider.counts(), (1, 1));
}

#[tokio::test]
async fn a_worker_is_replaced_only_once_its_provider_says_it_has_gone() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let dead = started.worker().await;
    provider.worker().hang_up();
    dead.closed().await;
    provider.worker_dies();

    let left = started.hub.worker_v8_left_running(&started.workspace.id).await.unwrap();
    assert!(left.is_none());
    assert_eq!(provider.counts().0, 1, "asking what was left started a worker");
    let replacement = started.worker().await;

    assert!(started.answers(&replacement).await);
    assert_eq!(provider.counts().0, 2);
}

#[tokio::test]
async fn a_worker_that_never_dials_is_ended() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    provider.next_is_silent.store(true, Ordering::SeqCst);

    assert_eq!(started.refused().await, ErrorCode::Worker);
    assert_eq!(provider.counts(), (1, 2), "it was left running");

    let link = started.worker().await;
    assert!(started.answers(&link).await);
}

#[tokio::test]
async fn a_hub_that_has_left_its_worker_gives_out_no_link_and_goes() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    drop(started.worker().await);
    started.hub.leave_workers().await;

    assert_eq!(started.refused().await, ErrorCode::Conflict);
    assert_eq!(provider.counts(), (1, 1), "leaving ended it");

    let hub = Arc::downgrade(&started.hub);
    drop(started);
    waiting::task::until(waiting::LIMIT, "the hub to go", || hub.upgrade().is_none()).await;
}

#[tokio::test]
async fn a_late_worker_seven_arrival_cannot_stop_a_disconnected_replacement() {
    let (dir, provider) = (tempfile::tempdir().unwrap(), Arc::<TestProvider>::default());
    let started = Started::first(dir.path(), &provider).await;
    let hub = &started.hub;
    let id = &started.workspace.id;
    started.worker().await;
    let old = provider.worker().dial_as_seven(dir.path()).await;
    hub.close_worker(&started.workspace, provider.as_ref()).await;
    let replacement = started.worker().await;
    let worker = provider.worker();
    worker.hang_up();
    replacement.closed().await;
    waiting::task::wait("the old dial to be discarded", || old.close_reason().is_some()).await;
    worker.dial().await;
    let again = waiting::task::until_ok_async(waiting::LIMIT, || hub.ensure_worker_v8(id)).await;
    assert!(started.answers(&again).await);
    assert_eq!(provider.counts(), (2, 2));
}
