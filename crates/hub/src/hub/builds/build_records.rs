use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::model::{OtherBuild, RunId, WorkspaceId};
use tracing::{Instrument as _, debug, info, warn};

use super::super::Hub;
use crate::hub::observations::{Keeper, WorkerWord, WorkspaceWorkerBuild};
use crate::spans;
use crate::worker_link::WorkerLink;

impl Hub {
    /// Replaces `link` once two looks in a row find nothing in the workspace at work.
    pub(in super::super) async fn replace_once_idle(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        link: Arc<WorkerLink>,
    ) {
        let _ = self.start_replacing_once_idle(workspace_id, link).await;
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "how often a worker of another build is looked at, to replace it once nothing in its workspace is at work"
    )]
    pub(super) async fn start_replacing_once_idle(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        link: Arc<WorkerLink>,
    ) -> Option<tokio::task::JoinHandle<u32>> {
        let word = self.worker_word(&workspace_id, &link)?;
        self.worker_build_heard(&workspace_id, &word).await;
        let hub = self.clone();
        let span = spans::workspace(&workspace_id);
        Some(tokio::spawn(
            async move {
                let mut idle_before = false;
                let mut looks = 0u32;
                loop {
                    tokio::select! {
                        () = tokio::time::sleep(hub.timers.look_every) => {}
                        () = link.wait_closed() => break looks,
                    }
                    looks += 1;
                    let idle = hub.nothing_at_work_in(&workspace_id, &link);
                    if !idle {
                        // `other_builds` in the daemon's e2e tests counts these, to know two looks have kept it.
                        let build = link.build();
                        debug!(
                            name: "worker.other_build_kept",
                            %workspace_id,
                            build,
                            "Keeping a worker from another build, with something at work"
                        );
                    }
                    if idle && idle_before && hub.replace_if_idle(&workspace_id, &link).await {
                        break looks;
                    }
                    idle_before = idle;
                }
            }
            .instrument(span),
        ))
    }

    pub(crate) async fn worker_build_heard(&self, workspace_id: &WorkspaceId, word: &WorkerWord<'_>) {
        let build = OtherBuild { said: word.link().said_build().map(str::to_string) };
        word.said::<WorkspaceWorkerBuild>(workspace_id.clone(), build, self.now_ms()).await;
    }

    /// `true` once there's nothing more to wait for: it's stopped, been replaced already, or the hub is stopping. Under
    /// the workspace's gate, so the next worker can't start until this one has stopped.
    ///
    /// Work is recorded before it asks for the worker, so once nothing is at work, whatever wants the worker next finds
    /// it gone from the map and waits for the gate.
    pub(super) async fn replace_if_idle(&self, workspace_id: &WorkspaceId, link: &Arc<WorkerLink>) -> bool {
        let workspace = match self.workspace(workspace_id).await {
            Ok(workspace) => workspace,
            // Looked at again.
            Err(e) => {
                warn!(
                    name: "worker.other_build_unreplaced",
                    %workspace_id,
                    error = e.message,
                    "Couldn't replace a worker from another build"
                );
                return false;
            }
        };
        let gate = self.worker_gate(workspace_id);
        let mut cleared = gate.lock().await;
        if !self.nothing_at_work_in(workspace_id, link) {
            return false;
        }
        {
            let mut workers = self.workers.lock();
            // A hub that's stopping stops or leaves it, as it does every worker.
            if !link.is_current(&workers, workspace_id) || self.shutting_down.load(Ordering::SeqCst) {
                return true;
            }
            workers.remove(workspace_id);
        }
        // Let go of first, so each agent's exit as the worker stops changes nothing, even if a prompt is recorded
        // first. What each run kept goes now, since its exit may never reach the hub.
        let let_go: Vec<RunId> = {
            let sessions = self.sessions.lock();
            let here = sessions.live.values().filter(|session| &session.workspace_id == workspace_id);
            here.filter_map(|session| session.let_go_of_agent_on(link.id)).collect()
        };
        for run in let_go {
            self.keeper_went(Keeper::Run(run)).await;
        }
        info!(
            name: "worker.other_build_stopped",
            %workspace_id,
            build = link.build(),
            "Stopping a worker from another build, with nothing at work"
        );
        self.stop_and_clear(&workspace, link, &mut cleared, "replacing a worker from another build").await;
        true
    }

    pub(super) fn nothing_at_work_in(&self, workspace_id: &WorkspaceId, link: &WorkerLink) -> bool {
        let session_at_work = self
            .sessions
            .lock()
            .live
            .values()
            .any(|session| &session.workspace_id == workspace_id && session.status().is_active());
        !session_at_work
            && !self.setup_gates.lock().contains_key(workspace_id)
            && !self.terminals.open_in(workspace_id)
            && link.calls_under_way() == 0
    }
}
