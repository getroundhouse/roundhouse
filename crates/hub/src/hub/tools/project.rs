//! The project of a chat's workspace, which its agent reads with `get_project`.

use std::sync::Arc;

use protocol::capability::approvals::{Asks, Request};
use protocol::capability::calls::Call;
use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ApprovalId, SessionId, WorkspaceId};
use protocol::provider::Feature;
use protocol::worker::{ImageSetup, ProjectRead, RepositoryRead};

use super::super::Hub;

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateProject {
    provider: protocol::model::ProviderName,
    revision: protocol::model::Rev,
    script: String,
    reason: String,
}

impl Hub {
    /// Each repository by its name, with what GitHub calls it, and not its address, which is often a folder on the
    /// hub's machine.
    pub(super) async fn project_for_agent(&self, workspace_id: &WorkspaceId) -> Result<ProjectRead, ApiError> {
        let workspace = self.workspace(workspace_id).await?;
        let own = self.repo_of(&workspace).await?.id;
        let id = workspace.project_id.clone();
        let project = self.blocking(move |store| store.get_project(&id)).await?;
        let repositories = self.project_repositories(&project.id).await?;
        let repositories = repositories
            .iter()
            .map(|repo| RepositoryRead {
                name: repo.name.clone(),
                github: self.github_name_of(repo),
                asking: repo.id == own,
            })
            .collect();
        let mut images = Vec::new();
        let providers = self.providers();
        for (name, _, provider) in providers.configured() {
            if !providers.available(name, &project.id) || !provider.capabilities().has(Feature::BaseImages) {
                continue;
            }
            let settings = project.machines.get(name).cloned().unwrap_or_default();
            images.push(ImageSetup {
                provider: name.clone(),
                revision: project.rev,
                script: settings.image,
                size: settings.size.or_else(|| providers.settings(name).size(settings.preset.as_deref())),
                latest: project.images.iter().find(|i| i.provider == *name).cloned(),
            });
        }
        images.sort_by(|a, b| a.provider.cmp(&b.provider));
        Ok(ProjectRead { images, name: project.name, repositories })
    }
}

impl Hub {
    pub(super) async fn update_project(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        chat: &SessionId,
        change: UpdateProject,
    ) -> Result<ProjectRead, ApiError> {
        let project = self.project_for_agent(workspace).await?;
        let provider = change.provider;
        let setup = project
            .images
            .iter()
            .find(|i| i.provider == provider)
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "That provider doesn't offer base images."))?;
        if change.revision != setup.revision {
            return Err(ApiError::new(ErrorCode::Conflict, "The project changed. Read get_project again."));
        }
        if change.script == setup.script
            || change.script.len() > 65536
            || change.script.contains('\0')
            || change.reason.trim().is_empty()
            || change.reason.len() > 2048
        {
            return Err(ApiError::new(
                ErrorCode::InvalidRequest,
                "Provide a changed script of at most 64 KiB without null characters and a reason of up to 2048 bytes.",
            ));
        }
        let id = self.workspace(workspace).await?.project_id;
        let mut settings = self.machine_settings(&id, &provider).await?;
        let hub = tokio::task::spawn_blocking(crate::remote::machine::this_machine_name)
            .await
            .map_err(|e| crate::error::internal(e.to_string()))?;
        let current = self.current_base_image(&id, &provider).await?.is_some();
        let profile = self.providers().settings(&provider);
        let label = profile.label.as_deref().unwrap_or(provider.as_str());
        let input = serde_json::json!({
            "hub": hub, "current": current, "project": project.name, "provider": label, "provider_id": provider,
            "before": setup.script, "after": change.script
        });
        let call = Call::Mcp { server: "roundhouse".into(), tool: protocol::worker::UPDATE_PROJECT.into(), input };
        let request =
            Request { asks: Asks::Call { call }, suggested: Vec::new(), always: true, why: Some(change.reason) };
        let session = self.live_session(chat).await?;
        let approval = ApprovalId::for_project_change(&super::super::new_id());
        session.approve_project(approval, request).await?;
        settings.image = change.script;
        self.change_machine(ChangeMachine {
            project: id,
            provider,
            expected: change.revision,
            change: MachineChange::Save { settings },
        })
        .await?;
        self.project_for_agent(workspace).await
    }
}
