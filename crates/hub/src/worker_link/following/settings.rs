use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::ProviderName;
use protocol::provider::Feature;
use protocol::worker::link_settings::LinkSettingsClient;
use protocol::worker::{AwsSet, GitCredentialSet, ToolServersSet};
use providers::Provider;

use super::super::{Serves, WorkerLink, worker_calls};
use super::{Credential, Followed, Following, Servers};
use crate::hub::{Hub, ProjectsAwsRole};

worker_calls!(LinkSettingsClient {
    GitCredentialSet => set_git_credential -> (),
    ToolServersSet => set_tool_servers -> (),
    AwsSet => set_aws_role -> (),
});

/// What a worker is sent before it's used for anything, and again as it changes.
pub(crate) struct Settings {
    credential: Following<Credential>,
    /// `None` for a worker with no workspace, which runs no agent.
    tool_servers: Option<Following<Servers>>,
    /// `None` for a worker with no workspace, and on Local, whose processes use the machine's login.
    aws: Option<Following<ProjectsAwsRole>>,
}

impl Settings {
    pub(crate) async fn of(
        hub: &Hub,
        provider: &dyn Provider,
        serves: &Serves,
        left_running: bool,
    ) -> Result<Self, ApiError> {
        let name = ProviderName::from(provider.name());
        let supplied = provider.capabilities().has(Feature::ProjectGithub);
        let credential = match serves {
            Serves::Workspace { id, .. } => {
                // One left running takes the saved assignment. Local workers started before assignments used machine
                // logins.
                let managed =
                    if name.is_local() { !left_running && !hub.leaves_github_to_machine(&name) } else { supplied };
                let worker = hub.worker_credential(id.clone(), managed, left_running).await?;
                Credential::Workspace { worker, local: name.is_local() }
            }
            Serves::BaseImage { project } if supplied => {
                Credential::Project(project.clone(), hub.project_credentials())
            }
            Serves::BaseImage { .. } | Serves::ProjectGit => Credential::Machine,
        };
        let tool_servers = match serves {
            Serves::Workspace { project, .. } => Some(Servers::new(hub.sent_tool_servers(), project.clone())),
            Serves::BaseImage { .. } | Serves::ProjectGit => None,
        };
        let aws = match serves {
            Serves::Workspace { project, .. } => hub.projects_aws_role(&name, project).await?,
            Serves::BaseImage { .. } | Serves::ProjectGit => None,
        };
        Ok(Self {
            credential: Following(credential),
            tool_servers: tool_servers.map(Following),
            aws: aws.map(Following),
        })
    }

    /// `Unavailable` if the connection ended first, which says nothing of the worker.
    pub(crate) async fn apply(&mut self, link: &WorkerLink) -> Result<(), ApiError> {
        self.applied(link).await.map_err(|failed| {
            let code = if link.is_open() { ErrorCode::Worker } else { ErrorCode::Unavailable };
            ApiError::new(code, failed.message)
        })
    }

    async fn applied(&mut self, link: &WorkerLink) -> Result<(), ApiError> {
        let credential = self.credential.send(link)?;
        let tool_servers = self.tool_servers.as_mut().map(|servers| servers.send(link)).transpose()?;
        let aws = self.aws.as_mut().map(|aws| aws.send(link)).transpose()?;
        self.credential.taken(link, credential.await)?;
        if let (Some(servers), Some(answer)) = (&mut self.tool_servers, tool_servers) {
            servers.taken(link, answer.await)?;
        }
        if let (Some(aws), Some(answer)) = (&mut self.aws, aws) {
            aws.taken(link, answer.await)?;
        }
        Ok(())
    }

    /// Returns only once the worker has failed one, after which it has to be ended, so it can't go on with what the hub
    /// no longer has, such as pushing as a default that's since been disconnected.
    pub(crate) async fn follow(self, link: Arc<WorkerLink>) -> ApiError {
        tokio::select! {
            failed = self.credential.follow(&link) => failed,
            failed = follow_any(self.tool_servers, &link) => failed,
            failed = follow_any(self.aws, &link) => failed,
        }
    }
}

async fn follow_any<F: Followed>(followed: Option<Following<F>>, link: &WorkerLink) -> ApiError {
    match followed {
        Some(followed) => followed.follow(link).await,
        None => std::future::pending().await,
    }
}
