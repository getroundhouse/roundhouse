//! The workspace's owner decides what comes next. Whoever wins its claim does the work on the machine.

use std::collections::BTreeSet;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{BranchName, SessionId, Workspace, WorkspaceId};
use tokio::sync::oneshot;
use tracing::Instrument as _;

use crate::error::internal;
use crate::hub::Hub;
use crate::lifecycle::{Input, Work};
use crate::spans;

impl Hub {
    pub(crate) async fn workspace_archive(
        self: &Arc<Self>,
        id: WorkspaceId,
        force: bool,
    ) -> Result<Workspace, ApiError> {
        // Refused as everything that needs a ready workspace refuses one that isn't.
        self.ready_workspace(&id).await?;
        self.move_workspace(id, if force { Input::ArchiveAnyway } else { Input::Archive }).await
    }

    pub(crate) async fn workspace_restore(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        self.move_workspace(id, Input::Restore).await
    }

    /// Answers once the move ends, or as soon as a step has to be tried again. The move goes on if the caller leaves.
    async fn move_workspace(self: &Arc<Self>, id: WorkspaceId, input: Input) -> Result<Workspace, ApiError> {
        let (hub, span) = (self.clone(), spans::workspace(&id));
        let (reply, answer) = oneshot::channel();
        tokio::spawn(
            async move {
                let owner = match hub.workspace_lifecycle(&id).await {
                    Ok(owner) => owner,
                    Err(e) => return drop(reply.send(Err(e.into()))),
                };
                match hub.advance_workspace(&id, &owner, input).await {
                    Ok(Some(_)) => hub.see_through(id, owner, Some(reply)).await,
                    Ok(None) => drop(reply.send(Err(hub.unclaimed(&id, input).await))),
                    Err(e) => drop(reply.send(Err(e))),
                }
            }
            .instrument(span),
        );
        answer.await.unwrap_or_else(|_| Err(internal("the task moving a workspace ended without an answer")))
    }

    /// Another request moved it first.
    async fn unclaimed(&self, id: &WorkspaceId, input: Input) -> ApiError {
        match self.workspace(id).await {
            Err(e) => e,
            Ok(workspace) if matches!(input, Input::Restore) => {
                ApiError::new(ErrorCode::Conflict, format!("workspace {} isn't archived", workspace.name))
            }
            Ok(workspace) => {
                ApiError::new(ErrorCode::Conflict, format!("workspace {} is {:?}", workspace.name, workspace.status))
            }
        }
    }

    /// `None` where it isn't known, or HEAD was detached, which leaves the branch its record has.
    pub(super) fn checked_out_branch(&self, id: &WorkspaceId) -> Option<BranchName> {
        self.branches_of(id).and_then(|branches| branches.checked_out().map(|branch| branch.name.clone()))
    }
}

/// One confirmation covers the worktrees and everything archiving stops, so it has to name each kind of work.
pub(super) fn work_said(work: &[(SessionId, Work)]) -> Option<String> {
    let kinds: BTreeSet<Work> = work.iter().map(|(_, work)| *work).collect();
    let what = protocol::words::listed(kinds.into_iter().map(|work| match work {
        Work::Turn => "turns in progress",
        Work::Approval => "turns waiting for approval",
        Work::Background => "background work",
        Work::Follow => "follows",
        Work::Prompt => "prompts still waiting",
        Work::Unknown => "agents that Roundhouse can't reach, which may be working",
    }))?;
    Some(format!(
        "Archiving will stop {what}. You'll lose any changes left uncommitted, even those made while you decide."
    ))
}
