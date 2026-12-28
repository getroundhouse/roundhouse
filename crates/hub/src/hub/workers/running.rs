use std::path::PathBuf;
use std::sync::Arc;

use protocol::client::{ApiError, error_chain};
use protocol::model::{InstanceId, WorkspaceId};
use providers::Provider;
use tokio::sync::Mutex as AsyncMutex;
use tracing::warn;

use crate::hub::Hub;
use crate::jobs;
use crate::worker_link::WorkerLink;

impl Hub {
    pub(in crate::hub) fn worker_gate(&self, workspace_id: &WorkspaceId) -> Arc<AsyncMutex<bool>> {
        self.worker_gates.lock().entry(workspace_id.clone()).or_default().clone()
    }

    /// `None` where there's no worker, and while there's one that isn't connected.
    pub(crate) fn running_worker(&self, workspace_id: &WorkspaceId) -> Option<Arc<WorkerLink>> {
        self.worker_v7.all_held().into_iter().find(|link| link.serves_now(workspace_id))
    }

    /// Of workspaces, and connected.
    pub(in crate::hub) fn running_workers(&self) -> Vec<Arc<WorkerLink>> {
        self.worker_v7.all_held()
    }

    pub(crate) async fn ensure_worker(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        if let Some(running) = self.running_worker(workspace_id) {
            return Ok(running);
        }
        jobs::step("starting the workspace's worker");
        self.ensure_worker_v7(workspace_id).await
    }

    pub(in crate::hub) fn worker_log(&self, instance_id: &InstanceId) -> Option<PathBuf> {
        self.worker_logs_dir.as_deref().map(|dir| protocol::paths::worker_log(dir, instance_id))
    }

    /// Only before a worker starts, since one that's running goes on writing to the log it has.
    pub(in crate::hub) fn tidy_worker_log(&self, instance_id: &InstanceId) {
        if let Some(log) = self.worker_log(instance_id) {
            telemetry_sdk::move_aside_if_long(&log);
        }
    }

    /// Returns whether that worked, since until it has, a new worker may find the instance taken.
    pub(in crate::hub) async fn clear_instance(&self, provider: &dyn Provider, instance_id: &InstanceId) -> bool {
        // First, so where its provider can't end the worker, the next start tries again rather than waiting for it to
        // dial.
        let owned = instance_id.clone();
        if let Err(e) = self.blocking(move |store| store.forget_dialing_worker(&owned)).await {
            warn!(name: "dialed.unforgotten", %instance_id, error = e.message, "Couldn't forget the worker that dialed the hub");
        }
        if let Err(e) = provider.end_worker(instance_id).await {
            warn!(name: "worker.unended", %instance_id, error = error_chain(&e), "Couldn't end the worker on an instance");
            return false;
        }
        self.disconnected.clear_on(instance_id);
        true
    }
}
