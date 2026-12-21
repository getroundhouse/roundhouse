use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{SetupStatus, Workspace, WorkspaceId};
use protocol::worker::{CancelSetup, SetupDone, SetupLog, SetupWorkspace};
use tokio::sync::watch;
use tracing::{Instrument as _, warn};

use super::Hub;
use super::ready::ReadyWorkspace;
use crate::spans;
use crate::worker_link::WorkerLink;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupPhase {
    Running,
    /// Setup has finished and the hub is recording the outcome; a rerun waits for that write instead of racing it.
    Finishing,
}

pub(super) struct SetupGate {
    /// Prompts, and a rerun that arrives while the outcome is being recorded, wait on this.
    done: watch::Sender<bool>,
    stop: watch::Sender<bool>,
    phase: SetupPhase,
}

#[cfg(test)]
impl SetupGate {
    pub(super) fn running() -> Self {
        Self { done: watch::channel(false).0, stop: watch::channel(false).0, phase: SetupPhase::Running }
    }

    /// With what turns true once it's told to stop, for a test to end it then, as the script would.
    pub(super) fn stoppable() -> (Self, watch::Receiver<bool>) {
        let (stop, stopped) = watch::channel(false);
        (Self { done: watch::channel(false).0, stop, phase: SetupPhase::Running }, stopped)
    }

    pub(super) fn finishing() -> (Self, watch::Sender<bool>) {
        let (done, _) = watch::channel(false);
        let gate = Self { done: done.clone(), stop: watch::channel(false).0, phase: SetupPhase::Finishing };
        (gate, done)
    }
}

impl Hub {
    /// Refuses with `Conflict` while another setup is running, and waits if the last one has only its outcome to
    /// record.
    async fn claim_setup_gate(
        &self,
        id: &WorkspaceId,
    ) -> Result<(watch::Sender<bool>, watch::Receiver<bool>), ApiError> {
        loop {
            let finishing = {
                let mut gates = self.setup_gates.lock();
                match gates.get(id) {
                    Some(gate) if gate.phase == SetupPhase::Running => {
                        return Err(ApiError::new(ErrorCode::Conflict, "setup is already running"));
                    }
                    Some(gate) => Some(gate.done.subscribe()),
                    None => {
                        let (done, _) = watch::channel(false);
                        let (stop, stopped) = watch::channel(false);
                        let gate = SetupGate { done: done.clone(), stop, phase: SetupPhase::Running };
                        gates.insert(id.clone(), gate);
                        break Ok((done, stopped));
                    }
                }
            };
            if let Some(mut finishing) = finishing {
                let _ = finishing.wait_for(|done| *done).await;
            }
        }
    }

    /// Returns the workspace as stored, so a reply says only what the hub has recorded.
    pub(super) async fn start_setup(self: &Arc<Self>, ready: ReadyWorkspace) -> Result<Workspace, ApiError> {
        let (done, stopped) = self.claim_setup_gate(ready.id()).await?;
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
                if let Some(gate) = hub.setup_gates.lock().get_mut(&id) {
                    gate.phase = SetupPhase::Finishing;
                }
                let marked = id.clone();
                let recorded = hub.blocking(move |store| store.set_workspace_setup(&marked, outcome)).await;
                // Release the gate before notifying so a rerun reacting to the notice never hits a stale gate.
                hub.setup_gates.lock().remove(&id);
                hub.work_changed();
                done.send_replace(true);
                match recorded {
                    Ok(workspace) => hub.notify(HubNotice::Workspace(workspace)),
                    Err(e) => warn!(name: "setup.unrecorded", workspace_id = %id, error = %e, "Couldn't record setup"),
                }
            }
            .instrument(span),
        );
        Ok(running)
    }

    /// The stop is sent only once the request to run the script is on its way, so the worker always knows which is
    /// meant.
    async fn run_setup(self: &Arc<Self>, ready: &ReadyWorkspace, mut stopped: watch::Receiver<bool>) -> SetupStatus {
        let workspace = ready.workspace();
        let started = async {
            let placement = self.workspace_placement(&workspace.id).await?;
            let link = self.ensure_worker(&workspace.id).await?;
            let (scripts, env) = self.workspace_scripts(workspace, &placement).await?;
            Ok::<_, ApiError>((placement, link, scripts.setup, env))
        };
        let (placement, link, script, env) = match started.await {
            Ok(started) => started,
            Err(e) => {
                warn!(name: "setup.unstarted", workspace_id = %workspace.id, error = e.message, "Setup couldn't start");
                return SetupStatus::Failed { code: None };
            }
        };
        let path = ready.path().to_owned();
        let request =
            SetupWorkspace { script: (!script.is_empty()).then_some(script), source: placement.source, path, env };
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

    /// Agents shouldn't start in a half-prepared worktree.
    pub(crate) async fn wait_for_setup(&self, workspace_id: &WorkspaceId) {
        let gate = self.setup_gates.lock().get(workspace_id).map(|gate| gate.done.subscribe());
        if let Some(mut gate) = gate {
            let _ = gate.wait_for(|done| *done).await;
        }
    }

    #[cfg(test)]
    pub(super) fn setup_gate_waiters(&self, workspace_id: &WorkspaceId) -> usize {
        self.setup_gates.lock().get(workspace_id).map_or(0, |gate| gate.done.receiver_count())
    }

    pub(crate) async fn workspace_setup_log(self: &Arc<Self>, id: WorkspaceId) -> Result<String, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        Ok(worktree.link().call(SetupLog { path }).await?.text)
    }

    pub(crate) async fn workspace_rerun_setup(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let ready = self.ready_worktree(&id).await?.into_ready();
        self.start_setup(ready).await
    }

    /// How a script asked for on a connection that has gone ends can't reach the hub. Before any agent is given
    /// anything, so none works beside a script nothing watches, and running setup again starts no second script.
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

    pub(crate) fn cancel_setup(&self, workspace_id: &WorkspaceId) {
        if let Some(gate) = self.setup_gates.lock().get(workspace_id) {
            gate.stop.send_replace(true);
        }
    }
}
