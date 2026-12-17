use std::path::Path;
use std::sync::Arc;

use protocol::client::tool_servers::ToolServerAdd;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    Project, ProjectId, Rev, ToolServer, ToolServerAuth, ToolServerId, ToolServerName, ToolServerUrl,
};
use tokio::sync::watch;

use super::SentToolServers;
use super::secret::{ToolServerSecret, read};
use crate::login_files::{Locked, LoginFiles, SecretsInMemory};
use crate::store::{AddingToolServer, InProjects, Store, StoreError};

/// One at a time, under its files' lock, so none finds another half done, and no two servers one project has are given
/// names agents would call the same. Synchronous, and only called off the async threads.
pub(crate) struct ToolServers {
    pub(super) store: Arc<Store>,
    pub(super) files: LoginFiles<ToolServerSecret>,
    /// The keys are in memory only while the hub runs, and in no log.
    pub(super) sent: watch::Sender<SentToolServers>,
}

/// A tool server after a change to it, with whether it changed, so the hub announces only what did. `projects` are
/// the records of those whose list of servers the change changed, which only adding one does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ToolServerChange {
    pub(crate) server: ToolServer,
    pub(crate) changed: bool,
    pub(crate) projects: Vec<Project>,
}

impl ToolServerChange {
    pub(crate) fn to(server: ToolServer) -> Self {
        Self { server, changed: true, projects: Vec::new() }
    }

    pub(crate) fn none(server: ToolServer) -> Self {
        Self { server, changed: false, projects: Vec::new() }
    }
}

/// `projects` are the records of those that had it, as they are without it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ToolServerRemoved {
    pub(crate) server: ToolServer,
    pub(crate) rev: Rev,
    pub(crate) projects: Vec<Project>,
}

pub(super) enum ToAdd {
    There(ToolServer),
    New(Adding),
}

pub(super) struct Adding {
    pub(super) id: ToolServerId,
    pub(super) name: ToolServerName,
    pub(super) url: ToolServerUrl,
    pub(super) auth: ToolServerAuth,
    pub(super) secret: Option<ToolServerSecret>,
    pub(super) project: Option<ProjectId>,
}

impl ToolServers {
    /// Opens the tool servers with what workers are to be sent worked out, before any link can follow it.
    pub(crate) fn new(store: Arc<Store>, data_dir: &Path) -> Self {
        Self::with_files(store, LoginFiles::new(data_dir))
    }

    pub(crate) fn in_memory(store: Arc<Store>, secrets: SecretsInMemory) -> Self {
        Self::with_files(store, LoginFiles::in_memory(secrets))
    }

    fn with_files(store: Arc<Store>, files: LoginFiles<ToolServerSecret>) -> Self {
        let servers = Self { store, files, sent: watch::Sender::new(SentToolServers::default()) };
        servers.publish(&servers.files.lock(), None);
        servers
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_client(
        &self,
        project: &ProjectId,
        client: &protocol::client::mcp_oauth::Saved,
    ) -> Result<(), ApiError> {
        let files = self.files.lock();
        let bind = |file: Option<&crate::login_files::LoginFile>| -> Result<(), ApiError> {
            let binding =
                crate::store::Binding::New { project, registration: &client.registration, name: &client.name, file };
            self.store.seed_oauth_client(&binding, &client.servers)?;
            Ok(())
        };
        if client.has_secret {
            let secret = ToolServerSecret::OAuth(protocol::client::mcp_oauth::ClientSecret::new("seeded-secret"));
            files.connect(&secret, |file| Ok((bind(Some(file))?, None)))
        } else {
            bind(None)
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_server(&self, server: &ToolServer, projects: Option<&[ProjectId]>) -> Result<(), ApiError> {
        let files = self.files.lock();
        let outcome = match &server.auth {
            ToolServerAuth::Key { .. } => {
                let secret = ToolServerSecret::Key(protocol::model::ToolServerKey::new("seeded-key"));
                files.connect(&secret, |file| {
                    self.store.seed_tool_server(server, Some(file), projects)?;
                    Ok(((), None))
                })
            }
            ToolServerAuth::SignIn { status } => {
                let secret =
                    ToolServerSecret::SignIn(Box::new(super::kept::KeptSignIn::seeded(server.url.clone(), *status)));
                files.connect(&secret, |file| {
                    self.store.seed_tool_server(server, Some(file), projects)?;
                    Ok(((), None))
                })
            }
            ToolServerAuth::Neither | ToolServerAuth::Unknown => {
                self.store.seed_tool_server(server, None, projects)?;
                Ok(())
            }
        };
        self.publish(&files, None);
        outcome
    }

    /// One of its ID is that server again, whatever else is asked, so it's looked for before anything is checked. The
    /// key is kept before the row is written, as [`Locked::connect`](crate::login_files::Locked::connect) says.
    #[cfg(test)]
    pub(crate) fn add(&self, asked: ToolServerAdd) -> Result<ToolServerChange, ApiError> {
        self.changing(|files| self.add_to(files, asked, None))
    }

    pub(super) fn add_to(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        asked: ToolServerAdd,
        project: Option<ProjectId>,
    ) -> Result<ToolServerChange, ApiError> {
        let Adding { id, name, url, auth, secret, project } = match self.adding(asked, project)? {
            ToAdd::There(server) => return Ok(ToolServerChange::none(server)),
            ToAdd::New(adding) => adding,
        };
        let project = project.as_ref();
        let adding = AddingToolServer { id: &id, name: &name, url: &url, auth: &auth, secret: None, project };
        let server = match secret {
            Some(secret) => files.connect(&secret, |file| {
                let adding = AddingToolServer { secret: Some(file), ..adding };
                Ok((self.store.add_tool_server(&adding)?, None))
            })?,
            None => self.store.add_tool_server(&adding)?,
        };
        self.added(server)
    }

    /// What adding `server` changed: its record, and that of each project that has it.
    pub(super) fn added(&self, server: ToolServer) -> Result<ToolServerChange, ApiError> {
        let projects = self.projects_with(&server.id)?;
        Ok(ToolServerChange { server, changed: true, projects })
    }

    fn projects_with(&self, id: &ToolServerId) -> Result<Vec<Project>, StoreError> {
        let mut projects = self.store.list_projects()?;
        projects.retain(|project| project.has_tool_server(id));
        Ok(projects)
    }

    /// What adding it to `project` would add, or to every project where that's none.
    pub(super) fn adding(&self, asked: ToolServerAdd, project: Option<ProjectId>) -> Result<ToAdd, ApiError> {
        let ToolServerAdd { id, name, url, auth } = asked;
        if let Some((server, _)) = self.store.tool_server(&id)? {
            return Ok(ToAdd::There(server));
        }
        let name = ToolServerName::typed(&name)?;
        let url = ToolServerUrl::typed(&url)?;
        let (auth, secret) = read(auth)?;
        self.free_in(&name, &id, project.as_ref())?;
        Ok(ToAdd::New(Adding { id, name, url, auth, secret, project }))
    }

    /// The file goes first, as [`Locked::disconnect`](crate::login_files::Locked::disconnect) says, so a hub that stops
    /// between never leaves a secret that was to be forgotten.
    pub(crate) fn remove(&self, id: &ToolServerId) -> Result<ToolServerRemoved, ApiError> {
        self.changing(|files| {
            let (server, secret) = self.store.tool_server(id)?.ok_or_else(|| gone(id))?;
            let had_it: Vec<ProjectId> = self.projects_with(id)?.into_iter().map(|project| project.id).collect();
            let remove = || Ok(self.store.remove_tool_server(id)?.ok_or_else(|| gone(id))?);
            let rev = match secret {
                Some(file) => files.disconnect(&file, remove)?,
                None => remove()?,
            };
            let mut projects = self.store.list_projects()?;
            projects.retain(|project| had_it.contains(&project.id));
            Ok(ToolServerRemoved { server, rev, projects })
        })
    }

    /// Tidies the servers' files, as [`Locked::tidy`](crate::login_files::Locked::tidy) says. A server whose secret is
    /// gone is removed, and each sign-in's record then says what its file does.
    pub(crate) fn tidy(&self) -> Result<(), ApiError> {
        self.changing(|files| {
            let named = self.store.tool_servers_with_secrets()?.into_iter().map(|(server, file)| (server.id, file));
            let named = named.map(|(id, file)| (Some(id), file));
            let shared = self.store.oauth_files()?.into_iter().map(|file| (None, Some(file)));
            files.tidy(named.chain(shared).map(|(id, file)| (CredentialOwner(id), file)).collect(), |owner| {
                // A missing client secret can be replaced. Don't detach an existing grant.
                if let Some(id) = &owner.0 {
                    self.store.remove_tool_server(id)?;
                }
                Ok(())
            })?;
            self.say_as_kept(files)
        })
    }

    /// As [`free`](ToolServers::free), for a server the hub has, among the projects that have it.
    pub(super) fn free_to_rename(&self, name: &ToolServerName, id: &ToolServerId) -> Result<(), ApiError> {
        let (_, projects) = self.store.tool_server_in_projects(id)?.ok_or_else(|| gone(id))?;
        self.free(name, id, &projects)
    }

    /// Refused where another server than `id` that one of `projects` has is called `name`, or what agents would call
    /// the same. Says which, and that agents would call them the same when the names as typed don't show it.
    pub(super) fn free(&self, name: &ToolServerName, id: &ToolServerId, projects: &InProjects) -> Result<(), ApiError> {
        let servers = self.store.tool_servers_in_projects()?;
        let taken = |(server, theirs): &&(ToolServer, InProjects)| {
            server.id != *id && server.name.is_same_for_agents(name) && theirs.could_share_one_with(projects)
        };
        let Some((has_it, _)) = servers.iter().find(taken) else {
            return Ok(());
        };
        let message = if has_it.name == *name {
            format!("another MCP server is called {name}")
        } else {
            let agents = has_it.name.for_agents();
            format!("agents would call {name} and the MCP server {} the same, {}", has_it.name, agents.as_str())
        };
        Err(ApiError::new(ErrorCode::Conflict, message))
    }
}

pub(super) fn gone(id: &ToolServerId) -> StoreError {
    StoreError::NotFound { kind: "MCP server", id: id.to_string() }
}

pub(crate) fn needs_project() -> ApiError {
    ApiError::new(ErrorCode::Unsupported, "Update Roundhouse to add an MCP server to a project.")
}

struct CredentialOwner(Option<ToolServerId>);

impl std::fmt::Display for CredentialOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(id) => write!(f, "{id}"),
            None => f.write_str("OAuth client"),
        }
    }
}
