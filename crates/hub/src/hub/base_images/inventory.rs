//! The hub chooses the build. Only its provider can say whether the disk is still there.

use std::collections::BTreeSet;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{InstanceId, ProjectId, ProviderName, Workspace};
use providers::{Provider, ProviderError};
use tracing::warn;

use super::super::Hub;
use super::super::observations::ProviderImages;
use crate::error::provider_failed;

/// The project's builds as of a successful provider listing. Losing the selected disk leaves no active
/// image even if the provider still has other builds. Those are available for an explicit rollback.
pub(super) struct ProjectImages {
    pub(super) active: Option<InstanceId>,
    pub(super) available: Vec<InstanceId>,
}

impl Hub {
    /// A new workspace and a restore both need a copy. Return the image actually copied so an age check
    /// after recovery never renews the one we just replaced.
    pub(in crate::hub) async fn make_workspace_instance(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
    ) -> Result<Option<InstanceId>, ApiError> {
        let mut from = self.base_image_for(&workspace.project_id, &workspace.provider).await?;
        let id = &workspace.instance_id;
        let settings = self.machine_settings(&workspace.project_id, &workspace.provider).await?;
        let size = self.resolved_size(&workspace.provider, &settings);
        let create = async |source: Option<&InstanceId>| provider.create(id, source, size).await;
        if let Err(error) = create(from.as_ref()).await {
            let Some(image) = &from else { return Err(provider_failed(&error)) };
            if !missing_source(&error, image) {
                return Err(provider_failed(&error));
            }
            // An image can disappear between the last list and the copy. Try at most one replacement.
            from = Some(self.recover_image(workspace, provider, image, &error).await?);
            create(from.as_ref()).await.map_err(|e| provider_failed(&e))?;
        }
        let instance_id = id.clone();
        self.blocking(move |store| store.instance_made(&instance_id)).await?;
        // After a first build or restart we have no list yet. A successful copy can stand even if
        // the provider can't list its other images. Don't ask it to list them for every workspace.
        if let Some(image) = &from
            && !self.observation_value::<ProviderImages>(&workspace.provider).is_some_and(|ids| ids.contains(image))
        {
            self.refresh_provider_images(&workspace.provider, provider).await;
        }
        Ok(from)
    }

    async fn recover_image(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        lost: &InstanceId,
        error: &ProviderError,
    ) -> Result<InstanceId, ApiError> {
        let (project, name) = (&workspace.project_id, &workspace.provider);
        let gate = self.base_image_gates.of(project, name);
        let mut building = gate.lock().await;
        if let Some(current) = self.current_base_image(project, name).await?
            && current.id != *lost
        {
            return Ok(current.id);
        }
        // A provider program reports NotFound without saying which ID was missing. Even a previous
        // empty list is too old to act on. A failed read gives no reason to replace anything.
        let images = self.read_project_images(project, name, provider).await?;
        if images.active.is_some() {
            return Err(provider_failed(error));
        }
        warn!(name: "base_image.missing", %project, provider = %name, image = %lost, "Base image missing from provider");
        let built = self.build_another_base_image(project, name).await;
        *building = built.is_err().then(|| self.now_ms());
        drop(building);
        self.publish_finished_build(project).await;
        built
    }

    /// The caller holds this project's build gate. The provider lists disks for all projects, and
    /// the store knows the order of this project's builds, including ones whose disks have gone.
    pub(super) async fn read_project_images(
        &self,
        project: &ProjectId,
        name: &ProviderName,
        provider: &dyn Provider,
    ) -> Result<ProjectImages, ApiError> {
        let images = self.read_provider_images(name, provider).await?;
        let (project, name) = (project.clone(), name.clone());
        let mut builds = self.blocking(move |store| store.base_images_newest_first(&project, &name)).await?;
        // Filtering first would silently select an older build.
        let active = builds.first().filter(|id| images.contains(*id)).cloned();
        builds.retain(|id| images.contains(id));
        Ok(ProjectImages { active, available: builds })
    }

    /// A failed list leaves the last reading at its original time.
    pub(super) async fn refresh_provider_images(&self, name: &ProviderName, provider: &dyn Provider) {
        if let Err(error) = self.read_provider_images(name, provider).await {
            warn!(name: "base_image.list_failed", provider = %name, error = error.message, "Couldn't list base images");
        }
    }

    /// Only images count. The provider can also list running workspaces and machines still being prepared.
    async fn read_provider_images(
        &self,
        name: &ProviderName,
        provider: &dyn Provider,
    ) -> Result<BTreeSet<InstanceId>, ApiError> {
        let started = self.now_ms();
        let listed = provider.list().await.map_err(|e| provider_failed(&e))?;
        let images: BTreeSet<_> = listed.into_iter().filter(|i| i.base_image).map(|i| i.instance_id).collect();
        self.observation_read_while::<ProviderImages>(name.clone(), images.clone(), started, || {
            self.providers().get(name).is_some()
        })
        .await;
        Ok(images)
    }
}

fn missing_source(error: &ProviderError, image: &InstanceId) -> bool {
    match error {
        ProviderError::NotFound(id) => id == image,
        ProviderError::Answered(reply) => reply.code == ErrorCode::NotFound,
        ProviderError::Unsupported(_) | ProviderError::Io { .. } => false,
    }
}
