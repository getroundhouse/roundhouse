//! A refusal is worded by [`crate::refusals`] as any other is, since the hub's message says what's wrong with what the
//! person typed.

use protocol::client::tool_servers;
use protocol::model::{ToolServer, ToolServerAuthGiven, ToolServerId};

use super::{Connection, Result};

impl Connection {
    /// `id` is a new one from [`new_tool_server_id`].
    pub fn tool_server_add(
        &self,
        id: &ToolServerId,
        name: &str,
        url: &str,
        auth: ToolServerAuthGiven,
    ) -> Result<ToolServer> {
        self.call(tool_servers::ToolServerAdd { id: id.clone(), name: name.to_string(), url: url.to_string(), auth })
    }

    pub fn tool_server_edit(&self, edit: tool_servers::ToolServerEdit) -> Result<ToolServer> {
        self.call(edit)
    }

    /// Returns its record as it last was, and the feed then says it has been removed.
    pub fn tool_server_remove(&self, id: &ToolServerId) -> Result<ToolServer> {
        self.call(tool_servers::ToolServerRemove { id: id.clone() })
    }
}

/// A new ID for a tool server, chosen by the client, so adding it again is the same server.
pub fn new_tool_server_id() -> ToolServerId {
    ToolServerId::from(uuid::Uuid::new_v4().to_string())
}
