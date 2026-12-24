//! Registration changes and changes to the set of servers using them share the credential lock.

use protocol::client::mcp_oauth::{Change, ClientSecret, Manage, Problem, Registration, Saved, Selection, Target};
use protocol::client::tool_sign_ins::ToolSignInTo;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{DeviceId, ProjectId, ToolServerId};
use tool_sign_in::{Client, ClientId, Renewable, Way, valid_secret};

use super::secret::{ToolServerSecret, refused};
use super::{SigningIn, ToolServers};
use crate::incoming::ClientAccess;
use crate::login_files::{Locked, LoginFile, Stored};
use crate::store::{Binding, InProjects, OAuthClient};

pub(crate) struct Reviewed {
    pub(crate) access: ClientAccess,
    pub(crate) target: Target,
    pub(crate) client: Selection,
}

impl std::fmt::Debug for Reviewed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reviewed").field("server", &self.target.server).finish_non_exhaustive()
    }
}

impl SigningIn {
    pub(crate) fn device(&self) -> Option<&DeviceId> {
        self.reviewed.as_ref().map(|review| &review.access.key)
    }
}

fn stale() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "The OAuth client or its connections changed. Review them again.")
}

fn name_of(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
        return Err(refused("Give the OAuth client a name."));
    }
    Ok(name)
}

#[derive(PartialEq, Eq)]
pub(crate) enum Credentials {
    Public,
    Secret(ClientSecret),
    Missing,
}

pub(crate) enum Prepared {
    Automatic,
    Supplied(Client),
    Failed(Problem),
}

fn credentials(files: &Locked<'_, ToolServerSecret>, app: &OAuthClient) -> Result<Credentials, ApiError> {
    if !app.saved.has_secret {
        return Ok(Credentials::Public);
    }
    let Some(file) = &app.file else { return Ok(Credentials::Missing) };
    match files.read(file) {
        Ok(Stored::Secret(ToolServerSecret::OAuth(value))) => Ok(Credentials::Secret(value)),
        Ok(Stored::Nothing) => Ok(Credentials::Missing),
        Ok(Stored::Newer) => Err(ApiError::new(ErrorCode::Unsupported, "A newer hub saved this secret.")),
        Ok(Stored::Secret(_)) | Err(_) => Err(crate::error::internal("Couldn't read the saved OAuth client secret.")),
    }
}

impl ToolServers {
    pub(crate) fn clients(&self, project: &ProjectId) -> Result<Vec<Saved>, ApiError> {
        let _files = self.files.lock();
        self.list_clients(project)
    }

    fn list_clients(&self, project: &ProjectId) -> Result<Vec<Saved>, ApiError> {
        self.store.get_project(project)?;
        Ok(self.store.oauth_clients(project)?.into_iter().map(|app| app.saved).collect())
    }

    pub(crate) fn manage_client(&self, access: &ClientAccess, request: Manage) -> Result<Vec<Saved>, ApiError> {
        let files = self.files.lock();
        access.authorize_json()?;
        let Manage { project, registration, revision, change } = request;
        let found = self.store.oauth_clients(&project)?.into_iter().find(|app| app.saved.registration == registration);
        let app = found.filter(|app| app.saved.revision == revision).ok_or_else(stale)?;
        match change {
            Change::Rename(name) => self.store.edit_oauth_client(app.id, name_of(&name)?, app.file.as_ref())?,
            Change::Replace { secret, confirmed } => {
                if app.saved.servers != confirmed || !app.saved.has_secret {
                    return Err(stale());
                }
                if !valid_secret(&secret) {
                    return Err(refused("Enter a valid client secret."));
                }
                files.connect(&ToolServerSecret::OAuth(secret), |file| {
                    self.store.edit_oauth_client(app.id, &app.saved.name, Some(file))?;
                    Ok(((), app.file))
                })?;
            }
            Change::Remove => {
                if !app.saved.servers.is_empty() {
                    return Err(stale());
                }
                files.unname(|| {
                    self.store.remove_oauth_client(app.id)?;
                    Ok(((), app.file))
                })?;
            }
        }
        self.list_clients(&project)
    }

    fn check_target(&self, target: &Target) -> Result<(), ApiError> {
        self.store.get_project(&target.project)?;
        let current = self.store.tool_server_in_projects(&target.server)?;
        match (target.existing, current) {
            (None, None) => Ok(()),
            (Some(rev), Some((server, projects)))
                if rev == server.rev && projects == InProjects::only([target.project.clone()]) =>
            {
                Ok(())
            }
            _ => Err(stale()),
        }
    }

    pub(crate) fn oauth_target(&self, target: &Target) -> Result<SigningIn, ApiError> {
        self.check_target(target)?;
        let Target { project, server, name, url, existing } = target.clone();
        let to = if existing.is_some() {
            ToolSignInTo::Edit { id: server, name: Some(name), url: Some(url) }
        } else {
            ToolSignInTo::NewInProject { project, id: server, name, url }
        };
        self.sign_in_target(to)
    }

    fn matching(&self, review: &Reviewed, issuer: &str) -> Result<Option<OAuthClient>, ApiError> {
        review.access.authorize_json()?;
        self.check_target(&review.target)?;
        let id = match &review.client {
            Selection::Automatic => return Ok(None),
            Selection::Saved { client_id, .. } | Selection::New { client_id, .. } => client_id,
        };
        let apps = self.store.oauth_clients(&review.target.project)?;
        let found = apps.into_iter().find(|app| {
            let key = &app.saved.registration;
            key.issuer == issuer && key.client_id == *id
        });
        match (&review.client, found) {
            (Selection::New { .. }, None) => Ok(None),
            (Selection::Saved { revision, .. }, Some(app)) if app.saved.revision == *revision => Ok(Some(app)),
            _ => Err(stale()),
        }
    }

    pub(crate) fn supplied(&self, review: &Reviewed, way: &Way) -> Result<Prepared, ApiError> {
        let files = self.files.lock();
        let found = self.matching(review, way.issuer().as_str())?;
        let (id, value) = match &review.client {
            Selection::Automatic => return Ok(Prepared::Automatic),
            Selection::Saved { client_id, .. } => {
                let value = match credentials(&files, &found.ok_or_else(stale)?)? {
                    Credentials::Secret(value) => Some(value),
                    Credentials::Public => None,
                    Credentials::Missing => return Ok(Prepared::Failed(Problem::MissingSecret)),
                };
                (client_id, value)
            }
            Selection::New { name, client_id, secret } => {
                if name_of(name).is_err() {
                    return Ok(Prepared::Failed(Problem::CheckName));
                }
                (client_id, secret.clone())
            }
        };
        let app = ClientId::given(id).and_then(|id| way.supplied(id, value));
        Ok(app.map_or(Prepared::Failed(Problem::CheckClient), Prepared::Supplied))
    }

    pub(super) fn with_binding<T>(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        review: &Reviewed,
        grant: &Renewable,
        save: impl FnOnce(Option<&Binding<'_>>) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let issuer = grant.issuer().as_str();
        let found = self.matching(review, issuer)?;
        let Selection::New { name, secret, client_id } = &review.client else {
            let binding = found.map(|app| Binding::Existing(app.id));
            return save(binding.as_ref());
        };
        let registration = Registration { issuer: issuer.to_owned(), client_id: client_id.clone() };
        let connect = |file: Option<&LoginFile>| {
            save(Some(&Binding::New {
                project: &review.target.project,
                registration: &registration,
                name: name_of(name)?,
                file,
            }))
        };
        match secret {
            Some(value) => {
                files.connect(&ToolServerSecret::OAuth(value.clone()), |file| Ok((connect(Some(file))?, None)))
            }
            None => connect(None),
        }
    }

    pub(super) fn renewal_credentials(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        id: &ToolServerId,
        grant: &Renewable,
    ) -> Result<Credentials, ApiError> {
        let Some(app) = self.store.bound_client(id)? else { return Ok(Credentials::Public) };
        let key = &app.saved.registration;
        if key.issuer != grant.issuer().as_str() || key.client_id != grant.client_id().as_str() {
            return Err(stale());
        }
        credentials(files, &app)
    }
}
