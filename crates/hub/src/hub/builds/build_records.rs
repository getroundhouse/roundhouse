use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::ApiError;
use protocol::model::{OtherBuild, SetupStatus, Workspace, WorkspaceId, WorkspaceStatus};
use tracing::{Instrument as _, debug, info, warn};

use crate::error::internal;
use crate::hub::Hub;
use crate::hub::observations::{WorkerWord, WorkspaceWorkerBuild};
use crate::lifecycle::Work;
use crate::spans;
use crate::worker_link::WorkerLink;

impl Hub {
    /// Stops `link`, which an earlier hub started, once two looks in a row find nothing in the workspace at work. The
    /// next worker starts when something needs it, so a restart doesn't keep one running for every workspace. One of
    /// this hub's build stays once it's found in use, as one this hub started does.
    #[expect(
        clippy::disallowed_methods,
        reason = "how often a worker an earlier hub started is looked at, to stop it once nothing in its workspace is at work"
    )]
    pub(in crate::hub) async fn stop_once_idle(self: &Arc<Self>, workspace: Workspace, link: Arc<WorkerLink>) {
        let another_build = link.is_another_build(self.build);
        if another_build && let Some(word) = self.worker_word(&workspace.id, &link) {
            self.worker_build_heard(&workspace.id, &word).await;
        }
        let hub = self.clone();
        let span = spans::workspace(&workspace.id);
        let stopping = async move {
            let mut idle_before = false;
            loop {
                tokio::select! {
                    () = tokio::time::sleep(hub.timers.look_every) => {}
                    _ = link.closed() => return,
                }
                let in_use = hub.in_use(&workspace.id, &link).await;
                if in_use && !another_build {
                    return;
                }
                let idle = !in_use && link.calls_under_way() == 0;
                if !idle && another_build {
                    // `other_builds` in the daemon's e2e tests counts these, to know two looks have kept it.
                    let (workspace_id, build) = (&workspace.id, link.said_build());
                    debug!(name: "worker.other_build_kept", %workspace_id, build, "Keeping a worker from another build, with something at work");
                }
                if idle && idle_before && hub.stop_if_idle(&workspace, &link).await {
                    return;
                }
                idle_before = idle;
            }
        };
        tokio::spawn(stopping.instrument(span));
    }

    pub(crate) async fn worker_build_heard(&self, workspace_id: &WorkspaceId, word: &WorkerWord<'_>) {
        let build = OtherBuild { said: word.link().said_build().map(str::to_string) };
        word.said::<WorkspaceWorkerBuild>(workspace_id.clone(), build, self.now_ms()).await;
    }

    /// `true` once there's nothing more to wait for: it's stopped, been replaced already, or the hub is stopping. Under
    /// the workspace's gate, so the next worker can't start until this one has stopped.
    ///
    /// Work is recorded before it asks for the worker, so once nothing is at work, whatever wants the worker next waits
    /// for the gate.
    pub(super) async fn stop_if_idle(self: &Arc<Self>, workspace: &Workspace, link: &Arc<WorkerLink>) -> bool {
        let provider = match self.provider(&workspace.provider) {
            Ok(provider) => provider,
            // Looked at again.
            Err(e) => {
                warn!(name: "worker.idle_unstopped", workspace_id = %workspace.id, error = e.message, "Couldn't stop a worker an earlier hub left");
                return false;
            }
        };
        let gate = self.worker_gate(&workspace.id);
        let mut cleared = gate.lock().await;
        if !link.serves_now(&workspace.id) || self.shutting_down.load(Ordering::SeqCst) {
            return true;
        }
        if self.in_use(&workspace.id, link).await || link.calls_under_way() > 0 {
            return false;
        }
        link.state().end();
        info!(name: "worker.idle_stopped", workspace_id = %workspace.id, build = link.said_build(), "Stopping a worker an earlier hub left, with nothing at work");
        self.stop_and_clear(workspace, provider.as_ref(), &mut cleared).await;
        true
    }

    /// `true` too where that can't be told. An idle agent uses a worker of this hub's build, but doesn't keep one of
    /// another build from being replaced.
    async fn in_use(self: &Arc<Self>, id: &WorkspaceId, link: &WorkerLink) -> bool {
        let at_work = self.at_work_in(id, link.is_another_build(self.build)).await.unwrap_or_else(|e| {
            warn!(name: "worker.idle_unknown", workspace_id = %id, error = e.message, "Couldn't tell whether anything is at work in a workspace");
            true
        });
        at_work || self.terminals.open_in(id)
    }

    async fn at_work_in(self: &Arc<Self>, id: &WorkspaceId, but_idle_agents: bool) -> Result<bool, ApiError> {
        let view = self.workspace_lifecycle(id).await.map_err(|e| internal(e.to_string()))?.view();
        let moving = {
            let view = view.borrow();
            view.status != WorkspaceStatus::Ready || view.setup == SetupStatus::Running
        };
        if moving {
            return Ok(true);
        }
        let idle_known = if but_idle_agents { self.schedulers.fresh() } else { HashSet::new() };
        let owned = id.clone();
        let at_risk = self.blocking(move |store| store.work_at_risk(&owned, &idle_known)).await?;
        // The hub follows for a chat, whichever worker it has.
        Ok(at_risk.iter().any(|(_, work)| !matches!(work, Work::Follow)))
    }
}
