//! Sees one claim through. Each phase asks the machine for its evidence, and only the evidence moves the workspace on.
//! With no evidence, the phase is tried again.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{Workspace, WorkspaceId};
use tokio::sync::oneshot;
use tracing::{info, warn};

use crate::error::internal;
use crate::hub::Hub;
use crate::lifecycle::{Action, Evidence, Input, Phase, WorkspaceHandle};

pub(super) type Reply = oneshot::Sender<Result<Workspace, ApiError>>;

/// Long enough not to press a provider that's failing.
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5);

pub(super) struct Proved {
    pub(super) evidence: Evidence,
    /// Why the workspace goes back to how it was.
    pub(super) refusal: Option<ApiError>,
}

impl Proved {
    pub(super) fn done(evidence: Evidence) -> Self {
        Self { evidence, refusal: None }
    }

    pub(super) fn refused(evidence: Evidence, why: ApiError) -> Self {
        Self { evidence, refusal: Some(why) }
    }
}

impl Hub {
    /// `reply` is for whoever made the claim. There's none for one that an earlier hub left.
    pub(super) async fn see_through(
        self: Arc<Self>,
        id: WorkspaceId,
        owner: WorkspaceHandle,
        mut reply: Option<Reply>,
    ) {
        // The last move may still be tidying up, as a restore does once the workspace is ready.
        let _alone = owner.moving().lock_owned().await;
        let mut refusal = None;
        // A phase begun before may have done its work already.
        let mut again = reply.is_none();
        while let Some(action) = current(&owner) {
            match self.step(&id, &owner, action, again).await {
                Ok(refused) => {
                    refusal = refused.or(refusal);
                    again = false;
                }
                Err(e) => {
                    warn!(name: "workspace.step_failed", workspace_id = %id, phase = ?action.phase, error = e.message, "Couldn't carry on moving a workspace");
                    if let Some(reply) = reply.take() {
                        let _ = reply.send(Err(e));
                    }
                    if self.shutting_down.load(Ordering::SeqCst) {
                        return;
                    }
                    self.before_trying_again(&id).await;
                    again = true;
                }
            }
        }
        let moved = self.workspace(&id).await;
        if let Ok(workspace) = &moved {
            info!(name: "workspace.moved", workspace_id = %id, status = ?workspace.status, "Finished moving a workspace");
        }
        if let Some(reply) = reply {
            let _ = reply.send(refusal.map_or(moved, Err));
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "paces the tries at a step that failed for a reason nothing announces"
    )]
    pub(in crate::hub) async fn before_trying_again(&self, id: &WorkspaceId) {
        tokio::time::sleep(TRY_AGAIN_AFTER).await;
        self.until_worker_reachable(id).await;
    }

    /// An error proves nothing, so the phase stays as it is.
    async fn step(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        action: Action,
        again: bool,
    ) -> Result<Option<ApiError>, ApiError> {
        let proved = match action.phase {
            // Nobody is left to hear a warning, and nothing has been closed.
            Phase::Checking if again => Proved::done(Evidence::Blocked),
            Phase::Checking => return self.check(id, owner, action).await,
            Phase::ClosingAdmission => self.close_admission(id, action).await?,
            Phase::Stopping => self.drain(id, action).await?,
            Phase::Recording => return self.until_recorded(id, owner, action).await.map(|()| None),
            Phase::Script => self.run_archive_script(id, action).await?,
            Phase::Verifying => self.verify(id, action).await?,
            Phase::Removing => self.remove(id, action, again).await?,
            Phase::Reopening => self.reopen(id).await?,
            Phase::Restoring => return self.restore(id, owner, action, again).await,
        };
        self.prove(id, owner, action, proved).await
    }

    pub(super) async fn prove(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        action: Action,
        Proved { evidence, refusal }: Proved,
    ) -> Result<Option<ApiError>, ApiError> {
        let moved = self.advance_workspace(id, owner, Input::Observed(action, evidence)).await?;
        if moved.is_none() {
            return Err(internal(format!("{evidence:?} doesn't follow {:?}", action.phase)));
        }
        Ok(refusal)
    }

    /// Each chat's own task records its end, and the workspace moves on with the last.
    async fn until_recorded(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        action: Action,
    ) -> Result<(), ApiError> {
        self.advance_workspace(id, owner, Input::RecheckChats).await?;
        // Only a hub that's closing drops the owner.
        let _ = owner.view().wait_for(|view| view.action() != Some(action)).await;
        Ok(())
    }
}

fn current(owner: &WorkspaceHandle) -> Option<Action> {
    owner.view().borrow().action()
}
