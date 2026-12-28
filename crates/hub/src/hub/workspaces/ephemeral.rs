//! Workspaces whose repository is a clone on `ClonePersistence::Ephemeral` compute, whose instances and clones are
//! destroyed on archive and recreated on restore.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{InstanceId, Workspace};
use protocol::provider::ClonePersistence;
use protocol::worker::{CaptureArchive, RepoSource, RestoreWorkspace};
use providers::Provider;
use tracing::{error, warn};

use crate::hub::Hub;
use crate::store::{InstanceStage, RecordedInstance, WorkspacePlacement};
use crate::worker_link::WorkerLink;

/// A workspace on a hub checkout never destroys the checkout, even if its provider declares `Ephemeral`.
pub(super) fn uses_ephemeral_clone(placement: &WorkspacePlacement) -> bool {
    placement.environment.clones == ClonePersistence::Ephemeral && placement.source.checkout().is_none()
}

impl Hub {
    async fn recorded_instance(&self, id: &InstanceId) -> Result<Option<RecordedInstance>, ApiError> {
        let owned = id.clone();
        self.blocking(move |store| store.recorded_instance(&owned)).await
    }

    /// Other errors than `NeedsForce` are ignored here, so the archive surfaces them at the right stage.
    pub(super) async fn probe_oversized_archive(link: &WorkerLink, source: &RepoSource) -> Option<String> {
        match link.capture_archive(CaptureArchive { source: source.clone(), force: false }).await {
            Err(e) if e.code == ErrorCode::NeedsForce => Some(e.message),
            _ => None,
        }
    }

    pub(super) async fn capture_and_save_archive(
        &self,
        workspace: &Workspace,
        link: &WorkerLink,
        source: &RepoSource,
        force: bool,
    ) -> Result<(), ApiError> {
        // One left by a restore that couldn't clear it would otherwise pass for this one if saving fails.
        self.remove_archived_git(&workspace.id).await;
        let archived = link.capture_archive(CaptureArchive { source: source.clone(), force }).await?;
        self.save_archived_git(&workspace.id, &archived).await
    }

    pub(super) async fn has_ready_instance(&self, workspace: &Workspace) -> Result<bool, ApiError> {
        let recorded = self.recorded_instance(&workspace.instance_id).await?;
        Ok(recorded.is_some_and(|instance| instance.stage == InstanceStage::Ready))
    }

    /// Every archive saves its commits before it removes the worktree, except one that a hub from before that began.
    /// The clone outlives the worktree, so they can still be saved. Never forced, since nobody chose to drop them.
    pub(super) async fn keep_archive_of_removed(
        self: &Arc<Self>,
        workspace: &Workspace,
        source: &RepoSource,
    ) -> Result<(), ApiError> {
        if self.has_archived_git(&workspace.id).await {
            return Ok(());
        }
        if !self.has_ready_instance(workspace).await? {
            error!(name: "archive.commits_lost", workspace_id = %workspace.id, "An archived workspace's machine went before its commits were saved");
            return Ok(());
        }
        let link = self.ensure_worker(&workspace.id).await?;
        self.capture_and_save_archive(workspace, &link, source, false).await
    }

    /// A failure to destroy is logged rather than returned, since the bundle is already synced and the instance is
    /// marked `Destroying` for startup or restore to finish.
    pub(super) async fn destroy_ephemeral_instance(self: &Arc<Self>, workspace: &Workspace, provider: &dyn Provider) {
        self.close_worker(workspace, provider).await;
        self.destroy_instance_best_effort(provider, &workspace.instance_id).await;
    }

    /// Leaves an instance with no bundle beside it, which still has the workspace's only commits.
    pub(super) async fn destroy_unrestored_instance(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
    ) -> Result<(), ApiError> {
        self.close_worker(workspace, provider).await;
        if self.has_archived_git(&workspace.id).await && self.recorded_instance(&workspace.instance_id).await?.is_some()
        {
            self.destroy_instance_best_effort(provider, &workspace.instance_id).await;
        }
        Ok(())
    }

    /// Restores the archived workspace on an instance made afresh. With no bundle and the instance still `Ready`, as
    /// one archived before bundles existed, it restores in place, so the only copy of its commits isn't destroyed.
    pub(super) async fn restore_ephemeral(
        self: &Arc<Self>,
        workspace: &Workspace,
        path: String,
        placement: WorkspacePlacement,
    ) -> Result<(), ApiError> {
        let archived = self.load_archived_git(&workspace.id).await?;
        let recorded = self.recorded_instance(&workspace.instance_id).await?;
        let in_place = archived.is_none() && recorded.as_ref().is_some_and(|r| r.stage == InstanceStage::Ready);
        if !in_place {
            let provider = self.provider(&workspace.provider)?;
            if recorded.is_some() {
                self.destroy_instance(provider.as_ref(), &workspace.instance_id).await?;
            }
            let (instance_id, provider_name) = (workspace.instance_id.clone(), workspace.provider.clone());
            self.blocking(move |store| store.instance_creating(&instance_id, &provider_name)).await?;
            // A copy of its project's base image, as a new workspace's is. Its worker takes the image's worktree over
            // as it puts the archived one back.
            self.make_workspace_instance(workspace, provider.as_ref()).await?;
        }
        let request =
            RestoreWorkspace { source: placement.source, path, branch: workspace.branch.clone(), archived: None };
        let link = self.ensure_worker(&workspace.id).await?;
        link.restore_workspace(request, archived).await?
    }

    async fn destroy_instance_best_effort(&self, provider: &dyn Provider, id: &InstanceId) {
        if let Err(e) = self.destroy_instance(provider, id).await {
            warn!(
                name: "instance.undestroyed",
                instance_id = %id,
                error = e.message,
                "Couldn't destroy an ephemeral instance, so it's tried again on a restart or a restore"
            );
        }
    }
}
