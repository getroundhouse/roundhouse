use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Workspace, WorkspaceId};
use tracing::{info, warn};

use crate::hub::Hub;

/// A look can fail at once, as while the workspace's provider is out of the settings.
const LOOKS_AT_LEAST_APART: Duration = Duration::from_secs(1);

pub(in crate::hub) fn not_connected() -> ApiError {
    ApiError::new(
        ErrorCode::Unavailable,
        "the workspace's worker isn't connected to the hub, and is waited for rather than replaced",
    )
}

impl Hub {
    /// Nothing here ends a worker because it's quiet, so it isn't replaced meanwhile. Each look waits `before_serving`
    /// for the dial, which only paces how often the hub's stopping is noticed.
    #[expect(clippy::disallowed_methods, reason = "paces the looks for a worker where one fails at once")]
    pub(in crate::hub) async fn wait_for_worker(self: Arc<Self>, workspace: Workspace) {
        let id = &workspace.id;
        while self.disconnected.contains(id) {
            let next_look = tokio::time::sleep(LOOKS_AT_LEAST_APART);
            let look = tokio::select! {
                look = self.worker_v8_left_running(id) => look,
                older = self.incoming.workers().older_dialed(&workspace.instance_id) => {
                    if self.shutting_down.load(Ordering::SeqCst) {
                        return;
                    }
                    let key = connection_iroh::remote_key(&older);
                    if let Err(e) = self.retire_older_worker(&workspace, key).await {
                        warn!(name: "worker.retirement_failed", workspace_id = %id, error = e.message, "Couldn't retire an older worker");
                        next_look.await;
                    }
                    continue;
                }
            };
            // A stopping hub needs the disconnected entry to end the worker through its provider.
            if self.shutting_down.load(Ordering::SeqCst) {
                return;
            }
            let failed = match look {
                Ok(Some(link)) => {
                    // Keep this wait through a connection lost before the worker listed its terminals.
                    if self.disconnected.clear_if(id, || link.is_open()) {
                        return;
                    }
                    continue;
                }
                // The provider confirmed the loss and worker_gone cleared the entry.
                Ok(None) => return,
                Err(failed) => failed,
            };
            match failed.code {
                ErrorCode::Unavailable | ErrorCode::Internal => next_look.await,
                // It was deleted meanwhile.
                ErrorCode::NotFound => return self.disconnected.clear(id),
                ErrorCode::Worker
                | ErrorCode::VersionMismatch
                | ErrorCode::InvalidRequest
                | ErrorCode::Conflict
                | ErrorCode::NeedsForce
                | ErrorCode::NameTaken
                | ErrorCode::Unknown
                | ErrorCode::Unauthorized
                | ErrorCode::Unsupported => {
                    warn!(name: "worker.unusable", workspace_id = %id, error = failed.message, "Ending a worker that dialed again and couldn't be used");
                    return self.end_unusable_worker(&workspace).await;
                }
            }
        }
    }

    /// A second dial can still be waiting when the replacement loses its connection. Check the key under
    /// the same gate that keeps the provider from starting a worker until its predecessor has gone.
    async fn retire_older_worker(self: &Arc<Self>, workspace: &Workspace, key: String) -> Result<(), ApiError> {
        let gate = self.worker_gate(&workspace.id);
        let mut cleared = gate.lock().await;
        let instance = workspace.instance_id.clone();
        if self.blocking(move |store| store.worker_scope(&instance, &key, None)).await?.is_none() {
            return Ok(());
        }
        let provider = self.provider(&workspace.provider)?;
        info!(name: "worker.older_ended", workspace_id = %workspace.id, "Ending a worker from before this hub's protocol");
        self.stop_and_clear(workspace, provider.as_ref(), &mut cleared).await;
        self.disconnected.clear(&workspace.id);
        Ok(())
    }

    async fn end_unusable_worker(self: &Arc<Self>, workspace: &Workspace) {
        match self.provider(&workspace.provider) {
            Ok(provider) => self.close_worker(workspace, provider.as_ref()).await,
            Err(e) => {
                warn!(name: "worker.unusable_unended", workspace_id = %workspace.id, error = e.message, "Couldn't end a worker that can't be used");
            }
        }
        // Where that failed, the next start tries again before anything else.
        self.disconnected.clear(&workspace.id);
    }

    /// Starting a worker would end the disconnected one, which may be at work. First waits for its provider to say
    /// whether it's gone, within what a starting hub gives one, so a request doesn't fail only because it wasn't asked.
    pub(in crate::hub) async fn refuse_while_disconnected(&self, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        if !self.disconnected.contains(workspace_id) {
            return Ok(());
        }
        let _ = tokio::time::timeout(self.timers.before_serving, self.disconnected.until_settled(workspace_id)).await;
        if self.disconnected.contains(workspace_id) { Err(not_connected()) } else { Ok(()) }
    }

    pub(crate) fn is_disconnected(&self, workspace_id: &WorkspaceId) -> bool {
        self.disconnected.contains(workspace_id)
    }

    /// Returns once the workspace's worker is connected again or has gone, so asking for one can succeed. At once for a
    /// workspace that isn't disconnected.
    pub(crate) async fn until_worker_reachable(&self, workspace_id: &WorkspaceId) {
        self.disconnected.until_cleared(workspace_id).await;
    }

    /// Ends the workers still disconnected as the hub stops for good, since nothing carries on with them. The hub has
    /// no connection to them, so their providers end them.
    pub(in crate::hub) async fn end_disconnected_workers(&self) {
        for workspace_id in self.disconnected.ids() {
            let provider = self.workspace(&workspace_id).await.and_then(|workspace| {
                self.provider(&workspace.provider).map(|provider| (provider, workspace.instance_id))
            });
            match provider {
                Ok((provider, instance_id)) => {
                    self.clear_instance(provider.as_ref(), &instance_id).await;
                }
                Err(e) => {
                    warn!(name: "worker.disconnected_unended", %workspace_id, error = e.message, "Couldn't end a worker the hub never reached");
                }
            }
        }
    }
}
