//! Running a workspace's setup script.

use std::sync::Arc;

use crate::spans;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{SetupStatus, Workspace, WorkspaceId};
use protocol::worker::{CancelSetup, SetupDone, SetupLog, SetupWorkspace};
use tokio::sync::watch;
use tracing::{Instrument as _, warn};

use super::Hub;
use super::ready::ReadyWorkspace;
use super::repo_source::workspace_env_for;
use crate::worker_link::WorkerLink;

/// A workspace's setup, from when the hub records it as running until it records how it ended.
pub(super) struct SetupGate {
    /// Prompts wait on this.
    done: watch::Sender<bool>,
    /// Asks for the script to be stopped, whether or not it has started yet.
    stop: watch::Sender<bool>,
}

#[cfg(test)]
impl SetupGate {
    /// One for a script that's running, as far as anything that only reads the hub's map of them can tell.
    pub(super) fn running() -> Self {
        Self { done: watch::channel(false).0, stop: watch::channel(false).0 }
    }
}

impl Hub {
    /// Records that setup is running, starts it in the background, and returns the workspace as stored,
    /// so a reply says only what the hub has recorded. Prompts wait for setup.
    pub(super) async fn start_setup(self: &Arc<Self>, ready: ReadyWorkspace) -> Result<Workspace, ApiError> {
        let (done, _) = watch::channel(false);
        let (stop, stopped) = watch::channel(false);
        self.setup_gates.lock().insert(ready.id().clone(), SetupGate { done: done.clone(), stop });
        self.work_changed();
        let marked = ready.id().clone();
        let running = self.blocking(move |store| store.set_workspace_setup(&marked, SetupStatus::Running)).await;
        let running = match running {
            Ok(running) => running,
            Err(e) => {
                self.setup_gates.lock().remove(ready.id());
                self.work_changed();
                done.send_replace(true);
                return Err(e);
            }
        };
        self.notify(HubNotice::Workspace(running.clone()));
        let hub = self.clone();
        let id = ready.id().clone();
        let span = spans::workspace(&id);
        tokio::spawn(
            async move {
                let outcome = hub.run_setup(&ready, stopped).await;
                let marked = id.clone();
                match hub.blocking(move |store| store.set_workspace_setup(&marked, outcome)).await {
                    Ok(workspace) => hub.notify(HubNotice::Workspace(workspace)),
                    Err(e) => warn!(name: "setup.unrecorded", workspace_id = %id, error = %e, "Couldn't record setup"),
                }
                hub.setup_gates.lock().remove(&id);
                hub.work_changed();
                done.send_replace(true);
            }
            .instrument(span),
        );
        Ok(running)
    }

    /// Asks the worker to stop the script once `stopped` says so. Only once the request to run it is on
    /// its way, so the worker always knows which script is meant, even if it hasn't started it yet.
    async fn run_setup(self: &Arc<Self>, ready: &ReadyWorkspace, mut stopped: watch::Receiver<bool>) -> SetupStatus {
        let workspace = ready.workspace();
        let started = async {
            let placement = self.workspace_placement(&workspace.id).await?;
            let link = self.ensure_worker(&workspace.id).await?;
            Ok::<_, ApiError>((placement, link))
        };
        let (placement, link) = match started.await {
            Ok(started) => started,
            Err(e) => {
                warn!(name: "setup.unstarted", workspace_id = %workspace.id, error = e.message, "Setup couldn't start");
                return SetupStatus::Failed { code: None };
            }
        };
        let (path, env) = (ready.path().to_owned(), workspace_env_for(workspace, &placement));
        let request = SetupWorkspace { source: placement.source, path, env };
        let finished = async {
            let running = link.send(request).await?;
            tokio::pin!(running);
            tokio::select! {
                reply = &mut running => reply,
                Ok(()) = async { stopped.wait_for(|stop| *stop).await.map(drop) } => {
                    let _ = link.call(CancelSetup).await;
                    running.await
                }
            }
        };
        match finished.await {
            Ok(SetupDone { code: Some(0) }) => SetupStatus::Succeeded,
            Ok(SetupDone { code }) => SetupStatus::Failed { code },
            Err(e) => {
                warn!(name: "setup.failed", workspace_id = %workspace.id, error = e.message, "Setup failed");
                SetupStatus::Failed { code: None }
            }
        }
    }

    /// Waits for setup, if it's running. Agents shouldn't start in a half-prepared worktree.
    pub(crate) async fn wait_for_setup(&self, workspace_id: &WorkspaceId) {
        let gate = self.setup_gates.lock().get(workspace_id).map(|gate| gate.done.subscribe());
        if let Some(mut gate) = gate {
            let _ = gate.wait_for(|done| *done).await;
        }
    }

    pub(crate) async fn workspace_setup_log(self: &Arc<Self>, id: WorkspaceId) -> Result<String, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        Ok(worktree.link().call(SetupLog { path }).await?.text)
    }

    pub(crate) async fn workspace_rerun_setup(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let ready = self.ready_worktree(&id).await?.into_ready();
        if self.setup_gates.lock().contains_key(&id) {
            return Err(ApiError::new(ErrorCode::Conflict, "setup is already running"));
        }
        self.start_setup(ready).await
    }

    /// Stops the setup script that a worker the hub has just taken up may still run. It was asked for on a connection
    /// that has gone, this hub's or an earlier hub's, so how it ends can't reach the hub, and the workspace's record
    /// says it failed. Before any agent is given anything, so none works beside a script nothing watches, and running
    /// setup again starts no second script beside it. Harmless when none runs, as [`CancelSetup`] says.
    pub(super) async fn stop_setup_left_running(&self, workspace_id: &WorkspaceId, link: &WorkerLink) {
        if let Err(e) = link.call(CancelSetup).await {
            warn!(
                name: "setup.left_running_unstopped",
                %workspace_id,
                error = e.message,
                "Couldn't stop a setup script the worker may still run"
            );
        }
    }

    /// Stops the setup script if it's running, or keeps it from starting if it hasn't yet. The workspace stays
    /// usable.
    pub(crate) fn cancel_setup(&self, workspace_id: &WorkspaceId) {
        if let Some(gate) = self.setup_gates.lock().get(workspace_id) {
            gate.stop.send_replace(true);
        }
    }
}
