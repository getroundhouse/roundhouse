//! Tool servers with the IDs a test chooses, and signed in to as it says, which only signing in to one makes.

use protocol::client::{ApiError, HubNotice};
use protocol::model::{Project, ProjectId, ToolServer, ToolServerId};

use super::super::Hub;
use crate::store::StoreError;
use crate::tool_servers::ToolServerChange;

impl Hub {
    /// Writes the server as it's given, and tells clients of it and of each project whose list of servers it changed.
    pub fn seed_tool_server(
        &self,
        server: &ToolServer,
        projects: Option<&[ProjectId]>,
    ) -> Result<ToolServer, ApiError> {
        let before = self.store.list_projects()?;
        self.tool_servers.seed_server(server, projects)?;
        let (stored, _) = self
            .store
            .tool_server(&server.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "tool_server", id: server.id.to_string() })?;
        let changed = |project: &Project| {
            !before.iter().any(|was| was.id == project.id && was.tool_servers == project.tool_servers)
        };
        let projects = self.store.list_projects()?.into_iter().filter(changed).collect();
        Ok(self.announce_tool_server(ToolServerChange { server: stored, changed: true, projects }))
    }

    /// Seed after the servers, before connecting the first app.
    pub fn seed_oauth_client(
        &self,
        project: &ProjectId,
        client: &protocol::client::mcp_oauth::Saved,
    ) -> Result<(), ApiError> {
        self.tool_servers.seed_client(project, client)
    }

    pub fn seed_project_tool_servers(
        &self,
        project_id: &ProjectId,
        servers: &[ToolServerId],
    ) -> Result<Project, ApiError> {
        let project = self.store.seed_project_tool_servers(project_id, servers)?;
        self.notify(HubNotice::Project(project.clone()));
        Ok(project)
    }
}
