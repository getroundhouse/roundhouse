//! The record says a workspace is being archived or restored from the moment it's asked, so every client shows it, and
//! only one request can do it at once.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{BranchName, Session, SessionStatus, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker::{ArchiveScript, CancelSetup, GitStatus, RemoveWorkspace, RestoreWorkspace};
use tokio::sync::oneshot;
use tracing::{error, warn};

use super::ephemeral::uses_ephemeral_clone;
use crate::error::internal;
use crate::hub::Hub;
use crate::hub::children::{archive_would_lose, would_lose};
use crate::hub::ready::ReadyWorkspace;
use crate::hub::repo_source::workspace_env_for;
use crate::session::Command;
use crate::store::{Ended, Move};
use crate::worker_link::WorkerLink;

impl Hub {
    pub(crate) async fn workspace_archive(
        self: &Arc<Self>,
        id: WorkspaceId,
        force: bool,
    ) -> Result<Workspace, ApiError> {
        // Refused as everything that needs a ready workspace refuses one that isn't.
        self.ready_workspace(&id).await?;
        let workspace = self.start_move(&id, Move::Archive).await?;
        self.finish_archive(workspace, force).await
    }

    pub(super) async fn finish_archive(
        self: &Arc<Self>,
        workspace: Workspace,
        force: bool,
    ) -> Result<Workspace, ApiError> {
        let id = &workspace.id;
        // Its worker stops watching the worktree, which isn't ready any more, before the worktree goes.
        self.changes_watching(id).await;
        // Until it's archived or put back, and taken once its other worktrees being made are made, so every one of them
        // is removed with it, and none is made after. Its record says it's being archived by now, so none starts.
        let _removing = self.child_gate(id).write_owned().await;
        let branch = match self.remove_worktree(&workspace, force).await {
            Ok(branch) => branch,
            Err(e) => return Err(self.put_back(id, Move::Archive, e).await),
        };
        // Once the worktree (and any ephemeral instance) is gone, never put the workspace back to Ready if recording
        // fails: leaving it Archiving lets startup settling finish it without tidying its saved bundle.
        self.record_archived(id, branch).await
    }

    pub(super) async fn record_archived(
        self: &Arc<Self>,
        id: &WorkspaceId,
        branch: Option<BranchName>,
    ) -> Result<Workspace, ApiError> {
        self.browser.close(id).await;
        if let Some(branch) = branch {
            let archived = id.clone();
            self.blocking(move |store| store.set_workspace_branch(&archived, &branch)).await?;
        }
        // Read again after what went with its worktree is forgotten, so the copy announced is the newest, and says no
        // branches.
        self.end_move(id, Move::Archive, Ended::Done, async |_| self.workspace(id).await).await
    }

    /// Returns the branch the workspace's own worktree was on, which the agent may have renamed.
    async fn remove_worktree(
        self: &Arc<Self>,
        workspace: &Workspace,
        force: bool,
    ) -> Result<Option<BranchName>, ApiError> {
        let id = &workspace.id;
        let path = workspace.path.clone().ok_or_else(|| internal("a workspace being archived has no path"))?;
        let placement = self.workspace_placement(id).await?;
        let ephemeral = uses_ephemeral_clone(&placement);
        let provider = self.provider(&workspace.provider)?;
        if ephemeral {
            // Clear any stale archive left by a failed cleanup on an earlier restore before capturing a new one.
            self.remove_archived_git(id).await;
        }
        let link = self.ensure_worker(id).await?;
        let owned = id.clone();
        let children = self.blocking(move |store| store.children_of(&owned)).await?;

        // Before anything changes, so refusing leaves the workspace as it was. A status that can't be read refuses too,
        // as `archive_would_lose` says, and forcing goes on without it.
        let status = link.call(GitStatus { path: path.clone() }).await;
        if !force {
            // Every worktree's losses, so forcing past one worktree's losses doesn't lose another's untold.
            let own = archive_would_lose(&status);
            let mut losses: Vec<String> = own.into_iter().chain(would_lose(&link, &children).await).collect();
            losses.extend(work_at_risk(&self.session_list(id.clone()).await?));
            if ephemeral
                && !losses.is_empty()
                && let Some(oversized) = Self::probe_oversized_archive(&link, &placement.source).await
            {
                losses.push(oversized);
            }
            if !losses.is_empty() {
                return Err(ApiError::new(ErrorCode::NeedsForce, losses.join("\n")));
            }
        }

        // Interrupt setup first, so the script isn't running in a worktree that's about to go.
        let _ = link.call(CancelSetup).await;
        self.call_off_follows_of(id).await?;
        let env = workspace_env_for(workspace, &placement);
        let script = self.machine_settings(&workspace.project_id, &workspace.provider).await?.archive;
        let script = ArchiveScript {
            script: (!script.is_empty()).then_some(script),
            source: placement.source.clone(),
            path: path.clone(),
            env,
        };
        run_archive_script(&link, id, script, force).await?;

        self.stop_workspace_agents(id).await?;
        // Again, now that none can start one, since an agent still running as the script ran could have, and marking
        // the workspace archived would end that one with no client told.
        self.call_off_follows_of(id).await?;
        // Its other worktrees first, so one that refuses leaves the workspace's worktree, and so does a hub that stops
        // part way, which the next then finds ready. Each checks again unless forced, because an agent may have
        // written files before it stopped.
        self.remove_children(&placement.source, &link, &path, &children, force).await?;
        if ephemeral {
            // Capture and persist durably BEFORE removing the worktree, so a size refusal, disk error or older worker
            // leaves the worktree untouched.
            self.capture_and_save_archive(workspace, &link, &placement.source, force).await?;
        }
        if let Err(e) = link.call(RemoveWorkspace { source: placement.source, path, force, own: None }).await {
            if ephemeral {
                self.remove_archived_git(id).await;
            }
            return Err(e);
        }
        if ephemeral {
            self.destroy_ephemeral_instance(workspace, &link, provider.as_ref()).await;
        } else {
            self.close_worker(workspace, &link, provider.as_ref()).await;
        }
        // Agents are expected to rename their branch to match the work. Restoring needs its real name.
        Ok(match status {
            Ok(status) => status.branch,
            Err(_) => None,
        })
    }

    async fn stop_workspace_agents(self: &Arc<Self>, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        for session in self.session_list(workspace_id.clone()).await? {
            let live = self.live_session(&session.id).await?;
            if !live.agent_running() {
                // Its waits were called off as archiving started. Archiving goes on whether or not they come off its
                // list.
                if let Err(e) = live.unlist_waits().await {
                    warn!(
                        name: "archive.waits_not_cleared",
                        session_id = %session.id,
                        error = %e,
                        "Couldn't take an archived chat's waits off its list"
                    );
                }
                continue;
            }
            let (reply, done) = oneshot::channel();
            live.command(Command::StopForArchive { reply }).await?;
            done.await.map_err(|_| internal("the session has stopped"))??;
        }
        Ok(())
    }

    pub(crate) async fn workspace_restore(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let workspace = self.start_move(&id, Move::Restore).await?;
        let link = match self.make_worktree_again(&workspace).await {
            Ok(made) => made,
            Err(e) => return Err(self.put_back(&id, Move::Restore, e).await),
        };
        match self.record_restored(&id, &link).await {
            Ok(restored) => Ok(restored),
            Err(e) => Err(self.put_back(&id, Move::Restore, e).await),
        }
    }

    pub(super) async fn record_restored(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
    ) -> Result<Workspace, ApiError> {
        let restored = self
            .end_move(id, Move::Restore, Ended::Done, async |restored| {
                // Once `Ready` is durable in SQLite, any saved archive bundle is no longer needed.
                self.remove_archived_git(id).await;
                let restored = ReadyWorkspace::new(restored)?;
                // The worktree has only the branch it's restored on now, which its record says before it's announced.
                self.watch_branches_from_now(&restored, link).await;
                Ok(self.ready_workspace(restored.id()).await?.into_workspace())
            })
            .await?;
        // A restored worktree has lost what setup made, since none of it is committed.
        self.start_setup(ReadyWorkspace::new(restored)?).await
    }

    async fn make_worktree_again(self: &Arc<Self>, workspace: &Workspace) -> Result<Arc<WorkerLink>, ApiError> {
        let path = workspace.path.clone().ok_or_else(|| internal("an archived workspace has no path"))?;
        let placement = self.workspace_placement(&workspace.id).await?;
        if uses_ephemeral_clone(&placement) {
            return self.restore_ephemeral(workspace, path, placement).await;
        }
        let link = self.ensure_worker(&workspace.id).await?;
        let request =
            RestoreWorkspace { source: placement.source, path, branch: workspace.branch.clone(), archived: None };
        link.call(request).await?;
        Ok(link)
    }

    async fn start_move(&self, id: &WorkspaceId, moving: Move) -> Result<Workspace, ApiError> {
        let owned = id.clone();
        if let Some(started) = self.blocking(move |store| store.start_move(&owned, moving)).await? {
            self.notify(HubNotice::Workspace(started.clone()));
            return Ok(started);
        }
        // Another request moved it first.
        let workspace = self.workspace(id).await?;
        Err(match moving {
            Move::Archive => {
                ApiError::new(ErrorCode::Conflict, format!("workspace {} is {:?}", workspace.name, workspace.status))
            }
            Move::Restore => ApiError::new(ErrorCode::Conflict, format!("workspace {} isn't archived", workspace.name)),
        })
    }

    pub(super) async fn end_move_put_back(
        self: &Arc<Self>,
        id: &WorkspaceId,
        moving: Move,
    ) -> Result<Workspace, ApiError> {
        self.end_move(id, moving, Ended::PutBack, async |put_back| Ok(put_back)).await
    }

    pub(super) async fn put_back(self: &Arc<Self>, id: &WorkspaceId, moving: Move, why: ApiError) -> ApiError {
        if let Err(e) = self.end_move_put_back(id, moving).await {
            error!(
                name: "archive.not_put_back",
                workspace_id = %id,
                ?moving,
                error = e.message,
                "Couldn't put back a workspace"
            );
        }
        why
    }

    /// The one place every move ends. Its worker watches only while the workspace is ready, and only a move changes
    /// that once the workspace is made, so a move that ended anywhere else could leave a workspace a client shows
    /// unwatched.
    async fn end_move(
        self: &Arc<Self>,
        id: &WorkspaceId,
        moving: Move,
        ended: Ended,
        before_announcing: impl AsyncFnOnce(Workspace) -> Result<Workspace, ApiError>,
    ) -> Result<Workspace, ApiError> {
        let owned = id.clone();
        let (recorded, told) = self.blocking(move |store| store.end_move(&owned, moving, ended)).await?;
        // Archived, or back to it as a restore that failed is, so its worktree is gone, and nothing said of it is kept
        // from now, as `crate::hub::observations` asks the database. Its worker says it again once it's restored. What
        // GitHub says of it stays, since Home draws an archived workspace's pull request.
        if recorded.status == WorkspaceStatus::Archived {
            self.worktree_observations_gone(id).await;
        }
        let announced = before_announcing(recorded).await;
        if let Ok(workspace) = &announced {
            self.notify(HubNotice::Workspace(workspace.clone()));
        }
        self.after_judging(told).await;
        // Announced or not, it's recorded, and awaited, so whoever asked for the move is answered once it's told.
        self.changes_watching(id).await;
        announced
    }
}

impl Hub {
    /// `None` where it isn't known, or HEAD was detached, which leaves the branch its record has.
    pub(super) fn checked_out_branch(&self, id: &WorkspaceId) -> Option<BranchName> {
        self.branches_of(id).and_then(|branches| branches.checked_out().map(|branch| branch.name.clone()))
    }
}

/// The same confirmation covers the worktrees and everything archiving stops. A finished turn can leave both
/// a command and a follow running, and a chat waiting for approval can have work in the background too.
pub(super) fn work_at_risk(chats: &[Session]) -> Option<String> {
    let mut work = Vec::new();
    if chats.iter().any(|chat| chat.status == SessionStatus::Running) {
        work.push("turns in progress");
    }
    if chats.iter().any(|chat| chat.status == SessionStatus::WaitingApproval || !chat.open_approvals.is_empty()) {
        work.push("turns waiting for approval");
    }
    if chats.iter().any(|chat| chat.status == SessionStatus::Background || !chat.background_tasks.is_empty()) {
        work.push("background work");
    }
    if chats.iter().any(|chat| !chat.follows.is_empty()) {
        work.push("follows");
    }
    let what = protocol::words::listed(work)?;
    Some(format!(
        "Archiving will stop {what}. You'll lose any changes left uncommitted, even those made while you decide."
    ))
}

async fn run_archive_script(
    link: &WorkerLink,
    id: &WorkspaceId,
    script: ArchiveScript,
    force: bool,
) -> Result<(), ApiError> {
    match link.call(script).await {
        Ok(()) => Ok(()),
        Err(e) if !force => Err(e),
        Err(e) => {
            warn!(
                name: "archive.script_failed",
                workspace_id = %id,
                error = e.message,
                "The archive script failed"
            );
            Ok(())
        }
    }
}
