use protocol::model::{Project, Session, SessionId, ToolServer, ToolServerId, ToolServerUrl};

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

    /// The first by name, for a client to say it's there already, though two can be at one URL. `edited` is the one
    /// being edited, which doesn't count.
    pub fn tool_server_at(&self, typed: &str, edited: Option<&ToolServerId>) -> Option<&ToolServer> {
        let url = ToolServerUrl::typed(typed).ok()?;
        self.records.tool_servers.iter().find(|server| server.url == url && Some(&server.id) != edited)
    }
}
