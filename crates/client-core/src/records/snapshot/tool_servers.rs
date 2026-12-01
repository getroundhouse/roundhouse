use protocol::model::{SessionId, ToolServer, ToolServerId, ToolServerUrl};

use super::Snapshot;
use crate::tool_servers::ToolServerNames;

impl Snapshot {
    /// By name. Empty until they've arrived.
    pub fn tool_servers(&self) -> &[ToolServer] {
        &self.records.tool_servers
    }

    pub fn tool_server_names(&self, session: &SessionId) -> ToolServerNames {
        ToolServerNames::of(&self.records.tool_servers, self.tool_servers_said(session))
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
