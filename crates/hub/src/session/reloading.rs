use std::sync::Arc;

use protocol::capability::Control;
use protocol::capability::setup::{ServerName, ServerState, ToolServerState};
use protocol::client::{ApiError, ErrorCode};

use crate::hub::{Hub, SessionKey, SessionToolServers};
use crate::scheduling::{ControlError, SessionHandle};

impl Hub {
    /// Asks the chat's agent to connect to `server` again. No agent is started for it.
    pub(crate) async fn reload_tool_server(
        self: &Arc<Self>,
        chat: &SessionHandle,
        server: &ServerName,
    ) -> Result<(), ApiError> {
        let session = chat.session().await?;
        if session.agent_capabilities.is_none() {
            return Err(ControlError::NotRunning.into());
        }
        let of = SessionKey { workspace_id: session.workspace_id, session_id: session.id };
        let said = self.observation_value::<SessionToolServers>(&of).unwrap_or_default();
        let said = said
            .iter()
            .find(|said| said.name == *server)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "the agent hasn't said it has that MCP server"))?;
        if let Some(control) = connecting(said)? {
            chat.control(control).await?;
        }
        Ok(())
    }
}

/// What has an agent connect to `server` again. `None` if it's already connecting.
pub(crate) fn connecting(server: &ToolServerState) -> Result<Option<Control>, ApiError> {
    let conflict = |why: &str| Err(ApiError::new(ErrorCode::Conflict, why));
    let name = server.name.clone();
    match server.state {
        ServerState::Connected => Ok(Some(Control::Reload { server: name })),
        ServerState::Failed | ServerState::NeedsSignIn => Ok(Some(Control::Reconnect { server: name })),
        ServerState::Starting => Ok(None),
        ServerState::Disabled => conflict("that MCP server is turned off in the CLI's own settings"),
        ServerState::Unknown => conflict("the agent hasn't said how that MCP server is"),
    }
}
