//! Tool servers with the IDs a test chooses, and signed in to as it says, which only signing in to one makes.

use protocol::client::{ApiError, HubNotice};
use protocol::model::{Repo, RepoId, ToolServer, ToolServerId};

use super::super::Hub;
use crate::store::StoreError;
use crate::tool_servers::ToolServerChange;

impl Hub {
    /// Writes the server as it's given, and tells clients of it and of each project whose list of servers it changed.
    pub fn seed_tool_server(&self, server: &ToolServer, projects: Option<&[RepoId]>) -> Result<ToolServer, ApiError> {
        let before = self.store.list_repos()?;
        self.tool_servers.seed_server(server, projects)?;
        let (stored, _) = self
            .store
            .tool_server(&server.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "tool_server", id: server.id.to_string() })?;
        let changed =
            |repo: &Repo| !before.iter().any(|was| was.id == repo.id && was.tool_servers == repo.tool_servers);
        let projects = self.store.list_repos()?.into_iter().filter(changed).collect();
        Ok(self.announce_tool_server(ToolServerChange { server: stored, changed: true, projects }))
    }

    pub fn seed_repo_tool_servers(&self, repo_id: &RepoId, servers: &[ToolServerId]) -> Result<Repo, ApiError> {
        let repo = self.store.seed_repo_tool_servers(repo_id, servers)?;
        self.notify(HubNotice::Repo(repo.clone()));
        Ok(repo)
    }
}
