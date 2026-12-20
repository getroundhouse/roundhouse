use std::sync::Arc;

use protocol::client::tool_server_checks::{NoToolList, ToolServerCheck, ToolServerChecked, ToolServerToCheck};
use protocol::client::{ApiError, ErrorCode};
use tokio::sync::{Semaphore, SemaphorePermit};
use tracing::{field, info};

use super::super::{Hub, off_thread};
use crate::tool_servers::{Checking, ToAsk};

/// How many servers can be asked for their tools at once, by checks and saves together. One person adds one server at
/// a time, so a few let others beside them, and keep a client that asks without end from having the hub hold many.
/// *Unconfirmed.*
pub(super) const MOST_CHECKING: usize = 4;

pub(super) struct Checks(Semaphore);

impl Default for Checks {
    fn default() -> Self {
        Self(Semaphore::new(MOST_CHECKING))
    }
}

impl Checks {
    pub(super) fn begin(&self) -> Result<SemaphorePermit<'_>, ApiError> {
        let message = "as many MCP servers are being asked for their tools as may be at once; try again in a moment";
        self.0.try_acquire().map_err(|_| ApiError::new(ErrorCode::Unavailable, message))
    }
}

impl Hub {
    /// Checks a tool server, on its request's own task, which goes on if its client goes.
    pub(crate) async fn tool_server_check(&self, asked: ToolServerCheck) -> Result<ToolServerChecked, ApiError> {
        if matches!(asked.of, ToolServerToCheck::Add(_)) {
            return Err(crate::tool_servers::needs_project());
        }
        let servers = Arc::clone(&self.tool_servers);
        let to_ask = match off_thread(move || servers.checking(asked)).await? {
            Checking::Nothing => return Ok(ToolServerChecked::NothingToAsk),
            Checking::Ask(to_ask) => to_ask,
        };
        let _asking = self.tool_sign_ins.checks.begin()?;
        Ok(match self.ask_for_tools(&to_ask).await {
            Ok(tools) => ToolServerChecked::Listed { tools },
            Err(why) => ToolServerChecked::NotListed { why },
        })
    }

    /// What came of it is logged by kind and status, so nothing of the URL, the key or what the server said is logged.
    pub(super) async fn ask_for_tools(&self, to_ask: &ToAsk) -> Result<u32, NoToolList> {
        let ToAsk { id, url, header } = to_ask;
        let listed = self.tool_sign_ins.client.list_tools(url, header.as_ref()).await;
        let came_of = match listed {
            Ok(tools) => ToolServerChecked::Listed { tools },
            Err(why) => ToolServerChecked::NotListed { why },
        };
        let server_id = id.as_ref().map(field::display);
        info!(name: "tool_server.checked", server_id, came_of = ?came_of, "Asked a tool server for its tools");
        listed
    }
}
