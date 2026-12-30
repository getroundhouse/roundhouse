use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SetupAttempt, Workspace, WorkspaceId};
use protocol::worker::SetupWorkspace;
use protocol::worker::setup::SetupOutcome;
use tracing::{Instrument as _, error, warn};

use super::Hub;
use super::ready::ReadyWorkspace;
use crate::lifecycle::{Input, WorkspaceHandle};
use crate::spans;
use crate::worker_link::WorkerLink;

impl Hub {
    /// Returns the workspace as stored, so a reply says only what the hub has recorded.
    pub(super) async fn start_setup(self: &Arc<Self>, ready: ReadyWorkspace) -> Result<Workspace, ApiError> {
        let id = ready.id().clone();
        let owner = self.workspace_lifecycle(&id).await?;
        let started = self.advance_workspace(&id, &owner, Input::StartSetup).await?;
        let Some(attempt) = started.and_then(|change| change.view.setup_attempt()) else {
            // It may have been archived since it was read.
            self.ready_workspace(&id).await?;
            return Err(ApiError::new(ErrorCode::Conflict, "setup is already running"));
        };
        self.set_up(ready, owner, attempt);
        self.workspace(&id).await
    }

    /// Saved here, then told to the worker by whatever follows the attempt.
    pub(crate) async fn skip_setup(self: &Arc<Self>, id: &WorkspaceId, attempt: SetupAttempt) -> Result<(), ApiError> {
        let owner = self.workspace_lifecycle(id).await?;
        self.advance_workspace(id, &owner, Input::SkipSetup(attempt)).await?;
        Ok(())
    }

    /// For an attempt the workspace's record has already begun.
    pub(super) fn set_up(self: &Arc<Self>, ready: ReadyWorkspace, owner: WorkspaceHandle, attempt: SetupAttempt) {
        let (hub, span) = (self.clone(), spans::workspace(ready.id()));
        tokio::spawn(
            async move {
                let id = ready.id().clone();
                let prepared = tokio::select! {
                    biased;
                    () = skipped(&owner, attempt) => return hub.setup_ended(&id, &owner, attempt, None).await,
                    prepared = hub.prepare_setup(&ready) => prepared,
                };
                let (link, request) = match prepared {
                    Ok(prepared) => prepared,
                    Err(e) => {
                        warn!(name: "setup.unstarted", workspace_id = %id, error = e.message, "Setup couldn't start");
                        return hub.setup_ended(&id, &owner, attempt, None).await;
                    }
                };
                // Asked once. With no answer the worker may be running it, so following it finds out.
                if let Err(e) = link.start_setup(attempt, request).await {
                    warn!(name: "setup.unconfirmed", workspace_id = %id, error = e.message, "A worker didn't confirm it started setup");
                }
                hub.follow_setup(id, owner, attempt).await;
            }
            .instrument(span),
        );
    }

    async fn prepare_setup(
        self: &Arc<Self>,
        ready: &ReadyWorkspace,
    ) -> Result<(Arc<WorkerLink>, SetupWorkspace), ApiError> {
        let workspace = ready.workspace();
        let placement = self.workspace_placement(&workspace.id).await?;
        let link = self.ensure_worker(&workspace.id).await?;
        let (scripts, env) = self.workspace_scripts(workspace, &placement).await?;
        let script = (!scripts.setup.is_empty()).then_some(scripts.setup);
        Ok((link, SetupWorkspace { script, source: placement.source, path: ready.path().to_owned(), env }))
    }

    /// Waits for the worker to say how the attempt ended, on whichever connection it has. Archiving ends the attempt
    /// itself, and leaves nothing to wait for.
    pub(super) async fn follow_setup(self: &Arc<Self>, id: WorkspaceId, owner: WorkspaceHandle, attempt: SetupAttempt) {
        let mut view = owner.view();
        let outcome = tokio::select! {
            _ = view.wait_for(|view| view.setup_attempt() != Some(attempt)) => return,
            outcome = self.setup_outcome(&id, &owner, attempt) => outcome,
        };
        let code = match outcome {
            Some(SetupOutcome::Exited(code)) => Some(code),
            Some(SetupOutcome::Stopped) => None,
            Some(SetupOutcome::Failed(why)) => {
                warn!(name: "setup.failed", workspace_id = %id, error = why, "Setup failed");
                None
            }
            None => {
                warn!(name: "setup.unknown", workspace_id = %id, "The worker running setup went before it said how setup ended");
                None
            }
        };
        self.setup_ended(&id, &owner, attempt, code).await;
    }

    /// `None` once the workspace's worker is one that never had the attempt.
    async fn setup_outcome(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        attempt: SetupAttempt,
    ) -> Option<SetupOutcome> {
        loop {
            match self.ensure_worker(id).await {
                Ok(link) => {
                    let skipping = async {
                        skipped(owner, attempt).await;
                        match link.cancel_setup(attempt).await {
                            // Only the worker knows when the script has gone.
                            Ok(()) => std::future::pending().await,
                            Err(e) => e.message,
                        }
                    };
                    let lost = tokio::select! {
                        ended = link.setup_outcome(attempt) => match ended {
                            Ok(outcome) => return outcome,
                            Err(e) => e.to_string(),
                        },
                        unsent = skipping => unsent,
                    };
                    warn!(name: "setup.unwatched", workspace_id = %id, error = lost, "Lost sight of a setup script");
                }
                Err(e) => {
                    warn!(name: "setup.worker_unreached", workspace_id = %id, error = e.message, "Couldn't reach the worker running setup");
                }
            }
            self.before_trying_again(id).await;
        }
    }

    async fn setup_ended(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        attempt: SetupAttempt,
        code: Option<i32>,
    ) {
        if let Err(e) = self.advance_workspace(id, owner, Input::SetupEnded(attempt, code)).await {
            error!(name: "setup.unrecorded", workspace_id = %id, error = e.message, "Couldn't record how setup ended");
        }
    }

    /// A setup is recorded as running before whatever starts it returns, so call this after that.
    #[cfg(test)]
    pub(in crate::hub) async fn setups_finished(&self) {
        waiting::task::wait("setup to finish", || self.schedulers.running_setups() == 0).await;
    }

    pub(crate) async fn workspace_setup_log(self: &Arc<Self>, id: WorkspaceId) -> Result<String, ApiError> {
        self.ready_worktree(&id).await?.link().setup_log().await
    }

    pub(crate) async fn workspace_rerun_setup(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        self.start_setup(self.ready_workspace(&id).await?).await
    }
}

/// Waits until it is. Also returns once another attempt has replaced it, or none is under way.
async fn skipped(owner: &WorkspaceHandle, attempt: SetupAttempt) {
    // An owner that has closed ends its work too.
    let _ = owner.view().wait_for(|view| view.setup_attempt() != Some(attempt) || view.skipping_setup()).await;
}
