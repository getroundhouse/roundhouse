use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommitId, InstanceId, ProjectId, ProviderName, RepositoryId};
use protocol::provider::Feature;
use protocol::worker::{BaseImagePrepared, PrepareBaseImage};
use providers::Provider;
use tracing::{info, warn};

use super::super::repo_source::resolve_placement;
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
        project: &ProjectId,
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
        project: &ProjectId,
        provider_name: &ProviderName,
    ) -> Result<Option<BaseImage>, ApiError> {
        let (project, name) = (project.clone(), provider_name.clone());
        self.blocking(move |store| store.current_base_image(&project, &name)).await
    }

    /// One that fails leaves nothing: its instance is destroyed, and the project has the image it had.
    pub(super) async fn build_base_image(
        self: &Arc<Self>,
        project: &ProjectId,
        provider_name: &ProviderName,
        provider: &Arc<dyn Provider>,
    ) -> Result<InstanceId, ApiError> {
        let id = InstanceId::from(new_id());
        let (instance_id, project_id, name) = (id.clone(), project.clone(), provider_name.clone());
        self.blocking(move |store| store.base_image_building(&instance_id, &project_id, &name)).await?;
        info!(
            name: "base_image.building",
            instance_id = %id,
            %project,
            provider = %provider_name,
            "Building a base image"
        );
        match self.build_on(&id, project, provider).await {
            Ok(commits) => {
                info!(
                    name: "base_image.built",
                    instance_id = %id,
                    %project,
                    repositories = commits.len(),
                    "Built a base image"
                );
                let instance_id = id.clone();
                self.blocking(move |store| store.base_image_built(&instance_id, &commits)).await?;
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

    /// Resolve every source before starting the machine. One worker prepares the worktrees, then the
    /// provider takes a single snapshot. The hub has no project image script to send yet.
    async fn build_on(
        self: &Arc<Self>,
        id: &InstanceId,
        project: &ProjectId,
        provider: &Arc<dyn Provider>,
    ) -> Result<BTreeMap<RepositoryId, CommitId>, ApiError> {
        let environment = provider.environment().await.map_err(|e| provider_failed(&e))?;
        let name = ProviderName::from(provider.name());
        let mut repositories = Vec::new();
        for repo in self.project_repositories(project).await? {
            let placement = resolve_placement(&repo, self.clone_url_of(&repo, &name), provider.name(), environment)?;
            let prepare =
                PrepareBaseImage { repo_name: repo.name, source: placement.source, script: None, env: Vec::new() };
            repositories.push((repo.id, prepare));
        }
        provider.create(id, None, None).await.map_err(|e| provider_failed(&e))?;
        let log = self.worker_log(id);
        let link = WorkerLink::open(
            Arc::clone(self),
            Arc::clone(provider),
            Serves::BaseImage,
            id.clone(),
            log.as_deref(),
            Opening::Started,
        )
        .await?;
        let prepared = prepare_repositories(&link, repositories).await;
        link.stop(STOP_GRACE).await;
        let commits = prepared?;
        provider.make_base_image(id).await.map_err(|e| provider_failed(&e))?;
        Ok(commits)
    }
}

async fn prepare_repositories(
    link: &WorkerLink,
    repositories: Vec<(RepositoryId, PrepareBaseImage)>,
) -> Result<BTreeMap<RepositoryId, CommitId>, ApiError> {
    let mut commits = BTreeMap::new();
    for (id, prepare) in repositories {
        let name = prepare.repo_name.clone();
        let BaseImagePrepared { code, commit, .. } = link.call(prepare).await.map_err(|mut error| {
            error.message = format!("Couldn't prepare {name} for the base image. {}", error.message);
            error
        })?;
        if code != Some(0) {
            let ended = code.map_or_else(|| "was stopped".to_string(), |code| format!("exited with {code}"));
            return Err(ApiError::new(ErrorCode::Worker, format!("the image script for {name} {ended}")));
        }
        commits.insert(id, commit);
    }
    Ok(commits)
}
