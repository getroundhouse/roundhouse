use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommitId, InstanceId, ProviderName, RepoId};
use protocol::provider::Feature;
use protocol::worker::{BaseImagePrepared, PrepareBaseImage};
use providers::Provider;
use tracing::{info, warn};

use super::super::{Hub, new_id};
use crate::error::provider_failed;
use crate::store::BaseImage;
use crate::worker_link::{Opening, STOP_GRACE, Serves, WorkerLink};

impl Hub {
    /// The image a new workspace of `project` on the provider is a copy of, built first where the project has none
    /// there, since no workspace starts on a machine without one. Where it has one, that's the image, and a newer one
    /// being built isn't waited for. `None` on a provider that keeps no base images.
    pub(in super::super) async fn base_image_for(
        self: &Arc<Self>,
        project: &RepoId,
        provider_name: &ProviderName,
    ) -> Result<Option<InstanceId>, ApiError> {
        let provider = self.provider(provider_name)?;
        if !provider.capabilities().has(Feature::BaseImages) {
            return Ok(None);
        }
        if let Some(current) = self.current_base_image(project, provider_name).await? {
            return Ok(Some(current.id));
        }
        // Held from a second look to the end of the build, so workspaces made together wait for the one image.
        let gate = self.base_image_gates.of(project, provider_name);
        let _building = gate.lock().await;
        if let Some(current) = self.current_base_image(project, provider_name).await? {
            return Ok(Some(current.id));
        }
        self.build_base_image(project, provider_name, &provider).await.map(Some)
    }

    pub(super) async fn current_base_image(
        &self,
        project: &RepoId,
        provider_name: &ProviderName,
    ) -> Result<Option<BaseImage>, ApiError> {
        let (repo, name) = (project.clone(), provider_name.clone());
        self.blocking(move |store| store.current_base_image(&repo, &name)).await
    }

    /// One that fails leaves nothing: its instance is destroyed, and the project has the image it had.
    pub(super) async fn build_base_image(
        self: &Arc<Self>,
        project: &RepoId,
        provider_name: &ProviderName,
        provider: &Arc<dyn Provider>,
    ) -> Result<InstanceId, ApiError> {
        let id = InstanceId::from(new_id());
        let (instance_id, repo, name) = (id.clone(), project.clone(), provider_name.clone());
        self.blocking(move |store| store.base_image_building(&instance_id, &repo, &name)).await?;
        info!(
            name: "base_image.building",
            instance_id = %id,
            %project,
            provider = %provider_name,
            "Building a base image"
        );
        match self.build_on(&id, project, provider).await {
            Ok(commit) => {
                info!(
                    name: "base_image.built",
                    instance_id = %id,
                    %project,
                    commit = commit.as_str(),
                    "Built a base image"
                );
                let instance_id = id.clone();
                self.blocking(move |store| store.base_image_built(&instance_id, &commit)).await?;
                Ok(id)
            }
            Err(failed) => {
                warn!(
                    name: "base_image.unbuilt",
                    instance_id = %id,
                    %project,
                    error = failed.message,
                    "Couldn't build a base image"
                );
                if let Err(left) = self.destroy_instance(provider.as_ref(), &id).await {
                    warn!(
                        name: "base_image.left",
                        instance_id = %id,
                        error = left.message,
                        "Couldn't destroy the instance of a base image that wasn't built, which the next hub does"
                    );
                }
                Err(failed)
            }
        }
    }

    /// Makes the instance, has a worker there clone the project and set the machine up, and has the provider keep it
    /// as an image. The provider ends whatever is left running there as it does.
    async fn build_on(
        self: &Arc<Self>,
        id: &InstanceId,
        project: &RepoId,
        provider: &Arc<dyn Provider>,
    ) -> Result<CommitId, ApiError> {
        let repo = {
            let project = project.clone();
            self.blocking(move |store| store.get_repo(&project)).await?
        };
        let placement = self.resolve_workspace_placement(&repo, provider.as_ref()).await?;
        provider.create(id, None, None).await.map_err(|e| provider_failed(&e))?;
        let log = self.worker_log(id);
        let (hub, serves) = (Arc::clone(self), Serves::BaseImage);
        let link =
            WorkerLink::open(hub, Arc::clone(provider), serves, id.clone(), log.as_deref(), Opening::Started).await?;
        // No script yet: a project's image script is the hub's to keep, and it keeps none until it has the setting.
        let preparing =
            PrepareBaseImage { repo_name: repo.name.clone(), source: placement.source, script: None, env: Vec::new() };
        let prepared = link.call(preparing).await;
        link.stop(STOP_GRACE).await;
        let BaseImagePrepared { code, commit, .. } = prepared?;
        if code != Some(0) {
            let ended = code.map_or_else(|| "was stopped".to_string(), |code| format!("exited with {code}"));
            return Err(ApiError::new(ErrorCode::Worker, format!("the project's image script {ended}")));
        }
        provider.make_base_image(id).await.map_err(|e| provider_failed(&e))?;
        Ok(commit)
    }
}
