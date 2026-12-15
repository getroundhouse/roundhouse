use std::sync::Arc;

use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{MachineSettings, Project, ProjectId, ProviderName};
use protocol::provider::{Capabilities, Feature};
use tracing::warn;

use super::super::Hub;
use crate::error::provider_failed;

impl Hub {
    pub(crate) async fn machine_settings(
        &self,
        project: &ProjectId,
        provider: &ProviderName,
    ) -> Result<MachineSettings, ApiError> {
        let project = project.clone();
        let name = provider.clone();
        self.blocking(move |store| store.machine_settings(&project, &name)).await
    }

    pub(super) fn resolved_size(
        &self,
        name: &ProviderName,
        settings: &MachineSettings,
    ) -> Option<protocol::provider::Size> {
        settings.size.or_else(|| self.providers().settings(name).size(settings.preset.as_deref()))
    }

    pub(super) async fn publish_images(&self, project: &ProjectId) -> Result<Project, ApiError> {
        let id = project.clone();
        let record = self.blocking(move |store| store.get_project(&id)).await?;
        self.notify(HubNotice::Project(record.clone()));
        Ok(record)
    }

    /// Once a client sees the result, it can immediately roll back, retry or save another script.
    /// Publish only after cleanup has released this provider's build lock.
    pub(super) async fn publish_finished_build(&self, project: &ProjectId) {
        if let Err(error) = self.publish_images(project).await {
            warn!(name: "base_image.publish_failed", error = error.message, "Couldn't publish image history");
        }
    }

    async fn apply_machine_change(&self, request: ChangeMachine) -> Result<(), ApiError> {
        if !self.blocking(move |store| store.change_machine(&request)).await? {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "The project changed or the image is unavailable. Review the current settings and try again.",
            ));
        }
        Ok(())
    }

    pub(crate) async fn change_machine(self: &Arc<Self>, request: ChangeMachine) -> Result<Project, ApiError> {
        let (project, name) = (request.project.clone(), request.provider.clone());
        let provider = self.project_provider(&project, &name)?;
        if matches!(request.change, MachineChange::Prefer { .. }) {
            self.apply_machine_change(request).await?;
            return self.publish_images(&project).await;
        }
        let mut gate = self
            .base_image_gates
            .of(&project, &name)
            .try_lock_owned()
            .map_err(|_| ApiError::new(ErrorCode::Conflict, "An image is already building on this provider."))?;
        provider.environment().await.map_err(|error| provider_failed(&error))?;
        let old = self.machine_settings(&project, &name).await?;
        let mut request = request;
        let reason = validate(&mut request.change, &provider.capabilities(), &old, &self.providers().settings(&name))?;
        let deletion = match &request.change {
            MachineChange::DeleteImage { image } => Some(image.clone()),
            MachineChange::RollBack { image } => {
                let images = self.read_project_images(&project, &name, provider.as_ref()).await?;
                if !images.available.contains(image) {
                    return Err(ApiError::new(
                        ErrorCode::Conflict,
                        "That image is no longer available on this provider.",
                    ));
                }
                None
            }
            MachineChange::Prefer { .. }
            | MachineChange::Save { .. }
            | MachineChange::Rebuild
            | MachineChange::Unknown => None,
        };
        self.apply_machine_change(request).await?;
        if let Some(image) = deletion {
            let result = self.finish_destroying_instance(provider.as_ref(), &image).await;
            self.refresh_provider_images(&name, provider.as_ref()).await;
            let updated = self.publish_images(&project).await?;
            result?;
            return Ok(updated);
        }
        let saved = self.publish_images(&project).await?;
        if let Some(reason) = reason {
            let hub = Arc::clone(self);
            tokio::spawn(async move {
                let result = hub.build_base_image(&project, &name, &provider, reason).await;
                *gate = result.is_err().then(|| hub.now_ms());
                if result.is_ok() {
                    hub.destroy_base_images_past_keeping(&project, &name, provider.as_ref()).await;
                }
                drop(gate);
                hub.publish_finished_build(&project).await;
            });
        }
        Ok(saved)
    }
}

fn validate(
    change: &mut MachineChange,
    offered: &Capabilities,
    old: &MachineSettings,
    profile: &protocol::model::ProviderSettings,
) -> Result<Option<&'static str>, ApiError> {
    let invalid = |why: &str| ApiError::new(ErrorCode::InvalidRequest, why);
    let images = offered.has(Feature::BaseImages);
    match change {
        MachineChange::Save { settings } => {
            settings.preferred = old.preferred;
            if let Some(preset) = &settings.preset
                && (settings.size.is_some() || !profile.sizes.contains_key(preset) || !offered.has(Feature::Sizes))
            {
                return Err(invalid("Choose an available size on this provider."));
            }
            if !images && !settings.image.is_empty() {
                return Err(invalid("This provider has no base images."));
            }
            if settings
                .size
                .iter()
                .chain(&settings.sizes)
                .any(|size| !offered.has(Feature::Sizes) || size.cpus == 0 || size.memory_mib == 0)
            {
                return Err(invalid("This provider can’t use that size."));
            }
            for script in [&settings.image, &settings.setup, &settings.archive] {
                if script.contains('\0') || script.len() > 64 * 1024 {
                    return Err(invalid("Use a script of at most 64 KiB without null characters."));
                }
            }
            if settings.image == old.image {
                Ok(None)
            } else {
                Ok(Some(if old.image.is_empty() { "Image script added" } else { "Image script changed" }))
            }
        }
        MachineChange::Rebuild if images => Ok(Some("Manual rebuild")),
        MachineChange::RollBack { .. } | MachineChange::DeleteImage { .. } if images => Ok(None),
        MachineChange::Rebuild | MachineChange::RollBack { .. } | MachineChange::DeleteImage { .. } => {
            Err(invalid("This provider has no base images."))
        }
        MachineChange::Prefer { .. } => Ok(None),
        MachineChange::Unknown => Err(invalid("Unknown project change.")),
    }
}
