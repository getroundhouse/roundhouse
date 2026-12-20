use protocol::capability::settings::Settings;
use protocol::client::sessions;
use protocol::model::{AgentKind, ClientRequestId, Session, SessionId, WorkspaceId};

use super::{Connection, Result};

impl Connection {
    pub fn session_create(
        &self,
        workspace_id: &WorkspaceId,
        agent: AgentKind,
        settings: Settings,
        client_request_id: Option<ClientRequestId>,
    ) -> Result<Session> {
        self.call(sessions::SessionCreate { workspace_id: workspace_id.clone(), agent, settings, client_request_id })
    }

    pub fn session_configure(&self, id: &SessionId, change: Settings) -> Result<Session> {
        self.call(sessions::SessionConfigure { id: id.clone(), settings: change })
    }
}
