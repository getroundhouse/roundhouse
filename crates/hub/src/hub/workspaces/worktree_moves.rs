//! The phases that look at, remove and restore a workspace's worktrees.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{BranchName, ChildWorktree, Workspace, WorkspaceId};
use protocol::worker::{GitStatus, RemoveWorkspace, RestoreWorkspace, WorktreeThere};
use tracing::warn;

use super::archiving::work_said;
use super::ephemeral::uses_ephemeral_clone;
use super::moving::Proved;
use crate::error::internal;
use crate::hub::Hub;
use crate::hub::children::{archive_would_lose, would_lose};
use crate::lifecycle::{Action, Evidence, Input, WorkspaceHandle};
use crate::store::WorkspacePlacement;
use crate::worker_link::WorkerLink;

struct Worktrees {
    path: String,
    placement: WorkspacePlacement,
    link: Arc<WorkerLink>,
    children: Vec<ChildWorktree>,
}

struct Found {
    losses: Vec<String>,
    branch: Option<BranchName>,
}

fn needs_force(losses: &[String]) -> ApiError {
    ApiError::new(ErrorCode::NeedsForce, losses.join("\n"))
}

impl Hub {
    async fn worktrees(self: &Arc<Self>, workspace: &Workspace) -> Result<Worktrees, ApiError> {
        let path = workspace.path.clone().ok_or_else(|| internal("a workspace being archived has no path"))?;
        let placement = self.workspace_placement(&workspace.id).await?;
        let link = self.ensure_worker(&workspace.id).await?;
        let children = self.children_there(&workspace.id, &link).await?;
        Ok(Worktrees { path, placement, link, children })
    }

    /// The warning names everything at once, so confirming it never loses something nobody mentioned.
    pub(super) async fn check(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        action: Action,
    ) -> Result<Option<ApiError>, ApiError> {
        let looked = async {
            let at = self.worktrees(&self.workspace(id).await?).await?;
            let found = at.look().await;
            Ok((at, found))
        };
        let (at, Found { mut losses, .. }) = match looked.await {
            Ok(looked) => looked,
            Err(e) => return self.prove(id, owner, action, Proved::refused(Evidence::Blocked, e)).await,
        };
        let evidence = Evidence::Inspected { files_at_risk: !losses.is_empty() };
        let checked = self.advance_workspace(id, owner, Input::Observed(action, evidence)).await?;
        let Some(risks) = checked.and_then(|change| change.warning) else { return Ok(None) };
        losses.extend(work_said(&risks.work));
        if uses_ephemeral_clone(&at.placement) {
            losses.extend(Self::probe_oversized_archive(&at.link, &at.placement.source).await);
        }
        Ok(Some(needs_force(&losses)))
    }

    /// Checks again unless confirmed, since an agent may have written files before it stopped. Saves everything a
    /// restore needs before anything is removed.
    pub(super) async fn verify(self: &Arc<Self>, id: &WorkspaceId, action: Action) -> Result<Proved, ApiError> {
        let workspace = self.workspace(id).await?;
        let at = self.worktrees(&workspace).await?;
        let found = at.look().await;
        if !action.confirmed && !found.losses.is_empty() {
            return Ok(Proved::refused(Evidence::Blocked, needs_force(&found.losses)));
        }
        // Agents are expected to rename their branch to match the work.
        if let Some(branch) = found.branch.or_else(|| self.checked_out_branch(id)) {
            let id = id.clone();
            self.blocking(move |store| store.set_workspace_branch(&id, &branch)).await?;
        }
        if uses_ephemeral_clone(&at.placement)
            && let Err(e) =
                self.capture_and_save_archive(&workspace, &at.link, &at.placement.source, action.confirmed).await
        {
            return Ok(Proved::refused(Evidence::Blocked, e));
        }
        Ok(Proved::done(Evidence::Verified))
    }

    pub(super) async fn remove(
        self: &Arc<Self>,
        id: &WorkspaceId,
        action: Action,
        again: bool,
    ) -> Result<Proved, ApiError> {
        let workspace = self.workspace(id).await?;
        let mut refusal = None;
        if !again {
            match self.remove_worktrees(&workspace, action.confirmed).await {
                Ok(()) => {
                    self.let_go_of_machine(&workspace).await?;
                    return Ok(Proved::done(Evidence::RemovalConfirmed));
                }
                Err(e) => refusal = Some(e),
            }
        }
        // It may have been removed with no answer, or by an earlier hub.
        if self.has_worktree(&workspace).await? {
            return Ok(Proved { evidence: Evidence::Blocked, refusal });
        }
        self.let_go_of_machine(&workspace).await?;
        Ok(Proved::done(Evidence::RemovalConfirmed))
    }

    /// Its other worktrees first, so one that can't be removed leaves the workspace worktree intact.
    async fn remove_worktrees(self: &Arc<Self>, workspace: &Workspace, force: bool) -> Result<(), ApiError> {
        let Worktrees { path, placement, link, children } = self.worktrees(workspace).await?;
        self.remove_children(&placement.source, &link, &path, &children, force).await?;
        link.call(RemoveWorkspace { source: placement.source, path, force, own: None }).await
    }

    async fn has_worktree(self: &Arc<Self>, workspace: &Workspace) -> Result<bool, ApiError> {
        let placement = self.workspace_placement(&workspace.id).await?;
        if uses_ephemeral_clone(&placement) && !self.has_ready_instance(workspace).await? {
            return Ok(false);
        }
        let path = workspace.path.clone().ok_or_else(|| internal("a workspace being moved has no path"))?;
        let link = self.ensure_worker(&workspace.id).await?;
        link.call(WorktreeThere { path }).await
    }

    async fn let_go_of_machine(self: &Arc<Self>, workspace: &Workspace) -> Result<(), ApiError> {
        self.browser.close(&workspace.id).await;
        let placement = self.workspace_placement(&workspace.id).await?;
        let provider = self.provider(&workspace.provider)?;
        if uses_ephemeral_clone(&placement) {
            self.keep_archive_of_removed(workspace, &placement.source).await?;
            self.destroy_ephemeral_instance(workspace, provider.as_ref()).await;
        } else {
            self.close_worker(workspace, provider.as_ref()).await;
        }
        Ok(())
    }

    /// The worker takes no more work once it has been asked to archive, so another takes its place.
    pub(super) async fn reopen(self: &Arc<Self>, id: &WorkspaceId) -> Result<Proved, ApiError> {
        let workspace = self.workspace(id).await?;
        let provider = self.provider(&workspace.provider)?;
        self.close_worker(&workspace, provider.as_ref()).await;
        self.ensure_worker(id).await?;
        if uses_ephemeral_clone(&self.workspace_placement(id).await?) {
            self.remove_archived_git(id).await;
        }
        Ok(Proved::done(Evidence::Usable))
    }

    pub(super) async fn restore(
        self: &Arc<Self>,
        id: &WorkspaceId,
        owner: &WorkspaceHandle,
        action: Action,
        again: bool,
    ) -> Result<Option<ApiError>, ApiError> {
        let workspace = self.workspace(id).await?;
        let mut refusal = None;
        let mut restored = false;
        if !again {
            match self.make_worktree_again(&workspace).await? {
                Ok(()) => restored = true,
                Err(refused) => refusal = Some(refused),
            }
        } else if self.has_worktree(&workspace).await? {
            restored = true;
        }
        if !restored {
            self.let_go_of_failed_restore(&workspace).await?;
            let refusal = refusal.unwrap_or_else(|| {
                ApiError::new(ErrorCode::Worker, "the worktree wasn't restored. Try restoring it again")
            });
            return self.prove(id, owner, action, Proved::refused(Evidence::RestoreFailed, refusal)).await;
        }
        self.prove(id, owner, action, Proved::done(Evidence::Restored)).await?;
        self.remove_archived_git(id).await;
        let ready = self.ready_workspace(id).await?;
        if let Some(link) = self.running_worker(id) {
            self.read_branches_now(&ready, &link).await;
        }
        // Restoring and starting setup are one commit, so no prompt gets in between them.
        let attempt = owner.view().borrow().setup_attempt();
        if let Some(attempt) = attempt {
            self.set_up(ready, owner.clone(), attempt);
        }
        Ok(None)
    }

    /// The outer error proves nothing. The inner one is a refusal, which left no worktree.
    async fn make_worktree_again(self: &Arc<Self>, workspace: &Workspace) -> Result<Result<(), ApiError>, ApiError> {
        let path = workspace.path.clone().ok_or_else(|| internal("an archived workspace has no path"))?;
        let placement = self.workspace_placement(&workspace.id).await?;
        if uses_ephemeral_clone(&placement) {
            return Ok(self.restore_ephemeral(workspace, path, placement).await);
        }
        // Nothing has been asked of a worker that can't be started.
        let link = match self.ensure_worker(&workspace.id).await {
            Ok(link) => link,
            Err(e) => return Ok(Err(e)),
        };
        let request =
            RestoreWorkspace { source: placement.source, path, branch: workspace.branch.clone(), archived: None };
        match link.restore_workspace(request, None).await {
            Err(unanswered) if unanswered.sent => Err(unanswered.into()),
            Err(unsent) => Ok(Err(unsent.into())),
            Ok(answered) => Ok(answered),
        }
    }

    async fn let_go_of_failed_restore(self: &Arc<Self>, workspace: &Workspace) -> Result<(), ApiError> {
        let provider = self.provider(&workspace.provider)?;
        if uses_ephemeral_clone(&self.workspace_placement(&workspace.id).await?) {
            self.destroy_unrestored_instance(workspace, provider.as_ref()).await
        } else {
            self.close_worker(workspace, provider.as_ref()).await;
            Ok(())
        }
    }
}

impl Worktrees {
    /// A status that can't be read is a loss, since nothing then says there's no work there.
    async fn look(&self) -> Found {
        let checkout = self.placement.source.checkout();
        let request = GitStatus { path: self.path.clone(), archive_checkout: checkout.map(str::to_owned) };
        let status = self.link.call(request).await;
        let own = archive_would_lose(&status);
        let losses = own.into_iter().chain(would_lose(&self.link, &self.children, checkout).await).collect();
        if let Err(e) = &status {
            warn!(name: "archive.status_unread", error = e.message, "Couldn't read a worktree being archived");
        }
        Found { losses, branch: status.ok().and_then(|status| status.branch) }
    }
}
