use protocol::client::github_repositories::RepositoryVisibility;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubRepositoryName, GithubToken, GithubUsername};
use serde_json::{Value, json};

use super::RepositoryFound;
use super::read::found;
use crate::client::within;
use crate::pull_requests::{Spent, failed, incomplete, string};
use crate::{Github, Leaving};

#[derive(Clone, Debug)]
pub struct Owner {
    pub login: GithubUsername,
    pub internal: bool,
    node: String,
}

impl Github {
    /// The account itself and organizations where GitHub allows it to create repositories.
    /// An installation acts only on the organization that installed it.
    pub async fn repository_owners(
        &self,
        token: &GithubToken,
        installed_on: Option<&GithubUsername>,
    ) -> Result<Vec<Owner>, ApiError> {
        let mut spent = Spent::new(Leaving::Nothing);
        if let Some(login) = installed_on {
            let query = format!(
                "query {{ organization(login:{}) {{ id login viewerCanCreateRepositories }} }}",
                json!(login.as_str())
            );
            let answer = self.spend(token, &query, &mut spent).await?;
            return Ok(self.organization_owner(token, &answer["data"]["organization"]).await?.into_iter().collect());
        }
        let mut owners = Vec::new();
        let mut after = String::new();
        loop {
            let query = format!(
                "query {{ viewer {{ id login organizations(first:100{after}) {{ nodes {{ id login viewerCanCreateRepositories }} pageInfo {{ hasNextPage endCursor }} }} }} }}"
            );
            let answer = self.spend(token, &query, &mut spent).await?;
            let viewer = &answer["data"]["viewer"];
            if viewer.is_null()
                && let Some(error) = answer["errors"].get(0)
            {
                return Err(failed(error));
            }
            if after.is_empty() {
                owners.push(owner(viewer)?);
            }
            let organizations = &viewer["organizations"];
            for org in organizations["nodes"].as_array().into_iter().flatten() {
                if let Some(owner) = self.organization_owner(token, org).await? {
                    owners.push(owner);
                }
            }
            let page = &organizations["pageInfo"];
            if page["hasNextPage"] != true {
                return Ok(owners);
            }
            after = format!(",after:{}", json!(string(page, "endCursor")?));
        }
    }

    async fn organization_owner(&self, token: &GithubToken, org: &Value) -> Result<Option<Owner>, ApiError> {
        if org["viewerCanCreateRepositories"] != true {
            return Ok(None);
        }
        let mut owner = owner(org)?;
        // Only the organization's REST settings say whether members can create internal repositories.
        let path = format!("/orgs/{}", owner.login);
        if let Ok(answer) = within(self.ask(http::Method::GET, &path, Some(token.as_str()), None)).await
            && answer.succeeded()
            && let Ok(settings) = serde_json::from_str::<Value>(&answer.body)
        {
            owner.internal = settings["members_can_create_internal_repositories"] == true;
        }
        Ok(Some(owner))
    }

    pub async fn create_repository(
        &self,
        token: &GithubToken,
        owner: &Owner,
        repository: &GithubRepositoryName,
        visibility: RepositoryVisibility,
    ) -> Result<RepositoryFound, ApiError> {
        let Some((login, name)) = repository.as_str().split_once('/') else { return Err(incomplete()) };
        if !login.eq_ignore_ascii_case(owner.login.as_str()) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "The repository owner has changed."));
        }
        let visibility = match visibility {
            RepositoryVisibility::Private => "PRIVATE",
            RepositoryVisibility::Public => "PUBLIC",
            RepositoryVisibility::Internal if owner.internal => "INTERNAL",
            RepositoryVisibility::Internal => {
                return Err(ApiError::new(
                    ErrorCode::InvalidRequest,
                    "This owner doesn't offer internal repositories.",
                ));
            }
        };
        let query = format!(
            "mutation {{ createRepository(input:{{ownerId:{},name:{},visibility:{visibility}}}) {{ repository {{ id nameWithOwner url sshUrl }} }} }}",
            json!(owner.node),
            json!(name)
        );
        let answer = self.spend(token, &query, &mut Spent::new(Leaving::Nothing)).await?;
        if let Some(error) = answer["errors"].get(0) {
            let why = error["message"].as_str().unwrap_or("GitHub refused the request.");
            return Err(ApiError::new(ErrorCode::Unavailable, format!("Couldn't create {repository}. {why}")));
        }
        let created = found(&answer["data"]["createRepository"]["repository"])?;
        if !created.said.repository.as_str().eq_ignore_ascii_case(repository.as_str()) {
            return Err(incomplete());
        }
        Ok(created)
    }
}

fn owner(node: &Value) -> Result<Owner, ApiError> {
    Ok(Owner { login: string(node, "login")?.into(), node: string(node, "id")?, internal: false })
}
