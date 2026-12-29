use std::sync::Arc;

use protocol::client::ApiError;
use test_worker::{Call, WorkerHandle};
use tokio::task::JoinHandle;

use super::super::{Followed, Following};
use crate::hub::Hub;
use crate::hub::tests::hub_with_a_worker;
use crate::worker_link::WorkerLink;

/// A link its own settings were applied on already.
pub(super) struct Linked {
    pub(super) link: Arc<WorkerLink>,
    pub(super) worker: WorkerHandle,
    pub(super) hub: Arc<Hub>,
    _dir: tempfile::TempDir,
}

impl Linked {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, link, worker) = hub_with_a_worker(dir.path()).await;
        Self { link, worker, hub, _dir: dir }
    }

    pub(super) fn asked<R: Call>(&self) -> Vec<R> {
        self.worker.asked()
    }

    /// Finishes once the worker has failed a set.
    pub(super) fn follow(&self, followed: impl Followed) -> JoinHandle<ApiError> {
        let link = self.link.clone();
        tokio::spawn(async move { Following(followed).follow(&link).await })
    }
}
