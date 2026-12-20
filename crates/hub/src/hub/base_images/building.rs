use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommitId, InstanceId, ProjectId, ProviderName, RepositoryId};
use protocol::provider::Feature;
use protocol::worker::{BaseImagePrepared, PrepareBaseImage, RunImageScript, SetupLog};
use providers::Provider;
use tracing::{info, warn};

use super::super::repo_source::resolve_placement;
use super::super::{Hub, new_id};
use crate::error::provider_failed;
use crate::store::BaseImage;
use crate::worker_link::{Opening, STOP_GRACE, Serves, WorkerLink};

impl Hub {
    /// The image to try copying. Workspaces wait for the first build and can use the last completed
    /// build while another runs. A missing disk is handled at copy time. `None` on a provider that
    /// keeps no base images.
    pub(in super::super) async fn base_image_for(
        self: &Arc<Self>,
        project: &ProjectId,
        provider_name: &ProviderName,
    ) -> Result<Option<InstanceId>, ApiError> {
        let provider = self.project_provider(project, provider_name)?;
        if !provider.capabilities().has(Feature::BaseImages) {
            return Ok(None);
        }
        if let Some(current) = self.current_base_image(project, provider_name).await? {
            return Ok(Some(current.id));
        }
        // Held from a second look to the end of the build, so workspaces made together wait for the one image.
        let gate = self.base_image_gates.of(project, provider_name);
        let building = gate.lock().await;
        if let Some(current) = self.current_base_image(project, provider_name).await? {
            return Ok(Some(current.id));
        }
        let result = self.build_base_image(project, provider_name, &provider, "First build").await;
        drop(building);
        self.publish_finished_build(project).await;
        result.map(Some)
    }

    pub(in super::super) async fn current_base_image(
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
        reason: &'static str,
    ) -> Result<InstanceId, ApiError> {
        let id = InstanceId::from(new_id());
        let (instance_id, project_id, name) = (id.clone(), project.clone(), provider_name.clone());
        self.blocking(move |store| store.begin_image(&instance_id, &project_id, &name, reason)).await?;
        self.publish_project(project).await?;
        info!(
            name: "base_image.building",
            instance_id = %id,
            %project,
            provider = %provider_name,
            "Building a base image"
        );
        match self.build_on(&id, project, provider).await {
            Ok((commits, allocated_bytes)) => {
                info!(
                    name: "base_image.built",
                    instance_id = %id,
                    %project,
                    repositories = commits.len(),
                    "Built a base image"
                );
                let instance_id = id.clone();
                self.blocking(move |store| store.base_image_built(&instance_id, &commits, allocated_bytes)).await?;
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
                let (image, why) = (id.clone(), failed.message.clone());
                self.blocking(move |store| store.fail_image(&image, &why)).await?;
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
    /// script runs once from their parent folder before the provider takes a single snapshot.
    async fn build_on(
        self: &Arc<Self>,
        id: &InstanceId,
        project: &ProjectId,
        provider: &Arc<dyn Provider>,
    ) -> Result<(BTreeMap<RepositoryId, CommitId>, Option<u64>), ApiError> {
        let environment = provider.environment().await.map_err(|e| provider_failed(&e))?;
        let name = ProviderName::from(provider.name());
        let mut repositories = Vec::new();
        for repo in self.project_repositories(project).await? {
            let placement = resolve_placement(&repo, self.clone_url_of(&repo, &name), provider.name(), environment)?;
            let prepare =
                PrepareBaseImage { repo_name: repo.name, source: placement.source, script: None, env: Vec::new() };
            repositories.push((repo.id, prepare));
        }
        let settings = self.machine_settings(project, &name).await?;
        provider.create(id, None, self.resolved_size(&name, &settings)).await.map_err(|e| provider_failed(&e))?;
        let log = self.worker_log(id);
        let link = WorkerLink::open(
            Arc::clone(self),
            Arc::clone(provider),
            Serves::BaseImage { project: project.clone() },
            id.clone(),
            log.as_deref(),
            Opening::Started,
        )
        .await?;
        let prepared = async {
            let names = repositories.iter().map(|(_, repo)| repo.repo_name.as_str()).collect::<Vec<_>>().join(", ");
            let mut prepared = format!("Prepared {names}.\n");
            let commits = prepare_repositories(&link, repositories, &mut prepared).await?;
            let instance = id.clone();
            let status = prepared.clone();
            self.blocking(move |store| store.record_image_output(&instance, &status)).await?;
            self.publish_project(project).await?;
            if !settings.image.trim().is_empty() {
                self.run_image_script(&link, id, project, settings.image, &prepared).await?;
            }
            Ok::<_, ApiError>(commits)
        }
        .await;
        link.stop(STOP_GRACE).await;
        let commits = prepared?;
        let allocated = provider.make_base_image(id).await.map_err(|e| provider_failed(&e))?;
        Ok((commits, allocated))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "A running image script sends the last of its output to the settings page once a second"
    )]
    async fn run_image_script(
        &self,
        link: &WorkerLink,
        id: &InstanceId,
        project: &ProjectId,
        script: String,
        prepared: &str,
    ) -> Result<(), ApiError> {
        let run = link.call(RunImageScript { script });
        tokio::pin!(run);
        let mut previous = String::new();
        loop {
            let done = tokio::select! {
                status=&mut run=>Some(status?),
                ()=tokio::time::sleep(std::time::Duration::from_secs(1))=>None,
            };
            if let Ok(log) = link.call(SetupLog { path: String::new() }).await
                && log.text != previous
            {
                previous = log.text.clone();
                let id = id.clone();
                let output = format!("{prepared}{}", log.text);
                self.blocking(move |store| store.record_image_output(&id, &output)).await?;
                self.publish_project(project).await?;
            }
            if let Some(result) = done {
                return match result.code {
                    Some(0) => Ok(()),
                    Some(code) => {
                        Err(ApiError::new(ErrorCode::Worker, format!("The image script exited with {code}.")))
                    }
                    None => Err(ApiError::new(ErrorCode::Worker, "The image script was stopped.")),
                };
            }
        }
    }
}

async fn prepare_repositories(
    link: &WorkerLink,
    repositories: Vec<(RepositoryId, PrepareBaseImage)>,
    output: &mut String,
) -> Result<BTreeMap<RepositoryId, CommitId>, ApiError> {
    let mut commits = BTreeMap::new();
    for (id, prepare) in repositories {
        let name = prepare.repo_name.clone();
        let BaseImagePrepared { code, commit, warnings, .. } = link.call(prepare).await.map_err(|mut error| {
            error.message = format!("Couldn't prepare {name} for the base image. {}", error.message);
            error
        })?;
        if code != Some(0) {
            let ended = code.map_or_else(|| "was stopped".to_string(), |code| format!("exited with {code}"));
            return Err(ApiError::new(ErrorCode::Worker, format!("the image script for {name} {ended}")));
        }
        for warning in warnings {
            output.push_str("Warning: ");
            output.push_str(&warning);
            output.push('\n');
        }
        commits.insert(id, commit);
    }
    Ok(commits)
}
