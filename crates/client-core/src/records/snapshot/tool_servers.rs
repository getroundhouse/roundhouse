use std::collections::HashMap;
use std::sync::Arc;

use protocol::capability::setup::ServerIcon;
use protocol::model::{Project, Session, SessionId, ToolServer, ToolServerId};

use super::Snapshot;
use crate::tool_servers::ToolServerNames;

impl Snapshot {
    /// By name. Empty until they've arrived.
    pub fn tool_servers(&self) -> &[ToolServer] {
        &self.records.tool_servers
    }

    /// The hub's servers that the chat's project has, by name, as the project's record lists them. None until its
    /// workspace and its project have arrived.
    pub fn tool_servers_of(&self, session: &Session) -> impl Iterator<Item = &ToolServer> {
        let project = self.project_of(session);
        let theirs = move |server: &&ToolServer| project.is_some_and(|project| project.has_tool_server(&server.id));
        self.records.tool_servers.iter().filter(theirs)
    }

    pub fn tool_server_names(&self, session: &SessionId) -> ToolServerNames {
        let project = self.session(session).and_then(|session| self.project_of(session));
        ToolServerNames::of(&self.records.tool_servers, project, self.tool_servers_said(session))
    }

    fn project_of(&self, session: &Session) -> Option<&Project> {
        self.workspace(&session.workspace_id).and_then(|workspace| self.project(&workspace.project_id))
    }

    pub fn tool_server(&self, id: &ToolServerId) -> Option<&ToolServer> {
        self.records.tool_servers.iter().find(|server| server.id == *id)
    }

    pub fn tool_servers_in<'a>(&'a self, project: &'a Project) -> impl Iterator<Item = &'a ToolServer> {
        self.tool_servers().iter().filter(|server| project.has_tool_server(&server.id))
    }

    /// Only use artwork reported for this project's saved server. Names and URLs can belong to several accounts.
    pub fn tool_server_icons(&self, project: &Project) -> HashMap<ToolServerId, Arc<[ServerIcon]>> {
        let mut icons = HashMap::new();
        for workspace in self.workspaces().iter().filter(|w| w.project_id == project.id) {
            for session in self.sessions(&workspace.id) {
                for server in self.tool_servers_said(&session.id).unwrap_or_default() {
                    if let Some(id) = &server.hubs
                        && !server.icons.is_empty()
                        && project.has_tool_server(id)
                    {
                        icons.entry(id.clone()).or_insert_with(|| server.icons.clone());
                    }
                }
            }
        }
        icons
    }
}
