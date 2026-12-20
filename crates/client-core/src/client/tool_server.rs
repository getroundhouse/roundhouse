//! A refusal is worded by [`crate::refusals`] as any other is, since the hub's message says what's wrong with what the
//! person typed.

use protocol::client::tool_servers;
use protocol::model::{ToolServer, ToolServerId};

use super::{Connection, Result};

impl Connection {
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
