use std::sync::Arc;

use protocol::model::{Workspace, WorkspaceId};
use providers::Provider;
use tokio::time::{Instant, timeout_at};
use tracing::warn;

use crate::hub::Hub;
use crate::jobs;
use crate::worker_link::WorkerLink;

impl Hub {
    /// Returns once nothing of the workspace's worker is left on its instance, or its provider couldn't end it.
    pub(in crate::hub) async fn close_worker(self: &Arc<Self>, workspace: &Workspace, provider: &dyn Provider) {
        jobs::step("waiting for its turn to stop the workspace's worker");
        let gate = self.worker_gate(&workspace.id);
        let mut cleared = gate.lock().await;
        self.stop_and_clear(workspace, provider, &mut cleared).await;
    }

    /// Unless the workspace has another worker by now.
    pub(super) async fn end_failed_worker(self: &Arc<Self>, workspace: &Workspace, link: &Arc<WorkerLink>) {
        let provider = match self.provider(&workspace.provider) {
            Ok(provider) => provider,
            Err(e) => {
                warn!(name: "worker.failed_unended", workspace_id = %workspace.id, error = e.message, "Couldn't end a worker that failed");
                return link.close();
            }
        };
        let gate = self.worker_gate(&workspace.id);
        let mut cleared = gate.lock().await;
        let current = self.worker_v8.held(&workspace.instance_id);
        if current.is_some_and(|current| Arc::ptr_eq(&current, link)) {
            self.stop_and_clear(workspace, provider.as_ref(), &mut cleared).await;
        }
    }

    /// The caller holds the workspace's gate, whose `cleared` it is.
    pub(in crate::hub) async fn stop_and_clear(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        cleared: &mut bool,
    ) {
        // Until it's gone, so a stop dropped partway leaves the next worker to clear the instance first.
        *cleared = false;
        if let Some(link) = self.worker_v8.held(&workspace.instance_id) {
            jobs::step(format!("stopping {link}"));
            self.stop_link(&link, Instant::now() + self.timers.shutdown_grace).await;
        }
        self.retire_worker_v8(&workspace.instance_id);
        *cleared = self.clear_instance(provider, &workspace.instance_id).await;
        if *cleared {
            self.work_ended_with_worker(&workspace.id).await;
        }
    }

    /// Waits for it to end what it runs. Whatever is left is its provider's to end.
    pub(in crate::hub) async fn stop_link(&self, link: &WorkerLink, deadline: Instant) {
        link.state().end();
        if let Err(error) = link.stop(deadline.into_std()).await {
            // It can still have been asked.
            warn!(name: "worker.stop_unanswered", instance_id = %link.instance(), %error, "A worker didn't say it was stopping");
        }
        if timeout_at(deadline, link.closed()).await.is_err() {
            warn!(name: "worker.not_stopped", instance_id = %link.instance(), "A worker didn't stop in time");
        }
    }

    /// Only for a worker its provider says has gone. The caller holds the workspace's gate, whose `cleared` it is, so
    /// what the worker ran is recorded as ended before another starts.
    pub(in crate::hub) async fn worker_gone(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        cleared: &mut bool,
    ) {
        // It may have left agents.
        *cleared = false;
        *cleared = self.clear_instance(provider, &workspace.instance_id).await;
        self.work_ended_with_worker(&workspace.id).await;
    }

    async fn work_ended_with_worker(self: &Arc<Self>, workspace_id: &WorkspaceId) {
        self.chats_worker_gone(workspace_id).await;
        self.terminals_lost(workspace_id).await;
        self.disconnected.clear(workspace_id);
    }
}
