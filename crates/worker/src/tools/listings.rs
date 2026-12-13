use std::sync::Arc;

use protocol::capability::setup::{ServerIcon, ServerName, ServerTool};
use protocol::model::ToolServerId;
use serde_json::Value;

use super::Caller;
use super::mcp::Served;

#[derive(PartialEq, Eq, Hash)]
pub(crate) enum Source {
    BuiltIn(ServerName),
    Saved(ToolServerId),
}

/// Only what this run was shown. A server can list different tools for different credentials, or even for
/// different versions of MCP.
pub(crate) enum Listing {
    Tools { source: Source, tools: Arc<[ServerTool]>, cursor: Option<String>, next: Option<String> },
    Icons { id: ToolServerId, icons: Arc<[ServerIcon]> },
}

impl Caller {
    pub(super) fn listed(&self, served: Served, result: &Value) {
        if let Some(tools) = result["tools"].as_array() {
            let source = Source::BuiltIn(served.name().into());
            let tools = ServerTool::catalog(tools);
            let _sent = self.listings.try_send(Listing::Tools { source, tools, cursor: None, next: None });
        }
    }
}
