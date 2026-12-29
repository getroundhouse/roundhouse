//! The project of a chat's workspace, which its agent reads with `get_project`.

use protocol::client::ApiError;
use protocol::client::aws::RoleTest;
use protocol::client::roundhouse_link::PublicAddressStanding;
use protocol::model::{AwsRole, ProjectId, ProviderName, WorkspaceId, aws_trust};
use protocol::provider::Feature;
use protocol::worker::{ImageSetup, ProjectRead, RepositoryRead};

use super::super::Hub;
use super::configuring::revision_of;
use crate::error::internal;

/// A project's AWS role as its agent reads it.
#[derive(serde::Serialize)]
pub(super) struct AwsRead {
    revision: String,
    role: Option<AwsRole>,
    /// Whether AWS gave the hub credentials for the role just now. `None` with no role.
    #[serde(skip_serializing_if = "Option::is_none")]
    works: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
    /// `None` until the hub has its public address, which this names.
    #[serde(skip_serializing_if = "Option::is_none")]
    trust: Option<Trust>,
    /// What to do next, while no role works.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'static str>,
}

/// What the AWS account needs, for a role in it to trust the project.
#[derive(serde::Serialize)]
struct Trust {
    provider_url: String,
    audience: &'static str,
    policy: serde_json::Value,
}

impl Trust {
    fn of(hostname: &str, project: &ProjectId, role: Option<&AwsRole>) -> serde_json::Result<Self> {
        Ok(Self {
            provider_url: format!("https://{}", aws_trust::provider(hostname)),
            audience: aws_trust::AUDIENCE,
            policy: serde_json::from_str(&aws_trust::policy(hostname, project, role))?,
        })
    }
}

const ADDRESS_FIRST: &str =
    "AWS has to reach the hub's public address first. Read get_hub, and use configure_hub to ask for it if it's off.";

const IN_AWS: &str = "In the AWS account, make an IAM OIDC identity provider with trust's provider_url, its \
    audience as the client ID and no thumbprint, so that AWS gets the certificate itself. Make a role with trust's \
    policy, with ACCOUNT_ID filled in, and only the permissions the person asked for. Use what they manage AWS with. \
    If you can't sign in to AWS, write the change and ask them to apply it. Then use configure_project to ask for the \
    role.";

const TO_FIX: &str = "Find what problem describes in the AWS account. The account needs an IAM OIDC identity provider \
    with trust's provider_url and audience, and the role needs trust's policy. Change only what differs, with what they \
    manage AWS with. If you can't sign in to AWS, write the change and ask them to apply it. Then read get_project \
    again. Use configure_project only if the project needs a different role.";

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
        let providers = self.providers();
        let images = self.providers_of_images(&project.id).into_iter().map(|name| {
            let settings = project.machines.get(&name).cloned().unwrap_or_default();
            ImageSetup {
                revision: revision_of(&settings.image),
                script: settings.image,
                size: settings.size.or_else(|| providers.settings(&name).size(settings.preset.as_deref())),
                latest: project.images.iter().find(|i| i.provider == name).cloned(),
                provider: name,
            }
        });
        Ok(ProjectRead { images: images.collect(), name: project.name, repositories })
    }

    /// Those that build base images and that the project can use, in order.
    pub(super) fn providers_of_images(&self, project: &ProjectId) -> Vec<ProviderName> {
        let providers = self.providers();
        let mut names: Vec<_> = providers
            .configured()
            .filter(|(name, _, provider)| {
                providers.available(name, project) && provider.capabilities().has(Feature::BaseImages)
            })
            .map(|(name, ..)| name.clone())
            .collect();
        names.sort();
        names
    }

    pub(super) async fn aws_for_agent(&self, workspace: &WorkspaceId) -> Result<AwsRead, ApiError> {
        let project = self.workspace(workspace).await?.project_id;
        let read = project.clone();
        let role = self.blocking(move |store| store.aws_role(&read)).await?;
        let tried = match &role {
            Some(role) => Some(self.try_aws_role(project.clone(), role.clone()).await?),
            None => None,
        };
        let works = tried.as_ref().map(|tried| *tried == RoleTest::Works);
        let standing = self.public_address.status().standing;
        let next = if works == Some(true) {
            None
        } else if !matches!(standing, PublicAddressStanding::On { .. }) {
            Some(ADDRESS_FIRST)
        } else if role.is_some() {
            Some(TO_FIX)
        } else {
            Some(IN_AWS)
        };
        let problem = tried.and_then(|tried| match tried {
            RoleTest::Fails(why) => Some(why),
            RoleTest::Works | RoleTest::Unknown => None,
        });
        let trust = standing.hostname().map(|hostname| Trust::of(hostname, &project, role.as_ref())).transpose();
        let trust = trust.map_err(|error| internal(format!("reading a trust policy: {error}")))?;
        Ok(AwsRead { revision: revision_of(&role), role, works, problem, trust, next })
    }
}
