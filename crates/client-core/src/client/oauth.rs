use protocol::client::mcp_oauth::{Begin, Clients, Finish, Finished, Manage, McpOAuthClient, Review, Started, Target};
use protocol::model::{ProjectId, ToolSignInId};
use rrpc::Error;

use crate::{Connection, Hub, Reply, Result};

impl Connection {
    /// In-memory hubs attach their generated services after greeting the control pipe.
    #[cfg(any(test, feature = "testing"))]
    pub fn use_client_seven(&self, client: rrpc::Client) -> Result<()> {
        self.inner.seven.set(client).map_err(|_| Error::Conflict)?;
        Ok(())
    }

    fn oauth(&self) -> Result<McpOAuthClient> {
        if self.is_disconnected() {
            return Err(Error::Disconnected.into());
        }
        Ok(McpOAuthClient::new(self.application_client().ok_or(Error::Unsupported)?.clone()))
    }
}

impl Hub {
    pub fn has_mcp_oauth(&self) -> bool {
        self.ready().is_ok_and(|connection| connection.oauth().is_ok())
    }

    pub fn oauth_clients(&self, project: ProjectId) -> Reply<Clients> {
        self.start(move |connection| Ok(connection.oauth()?.clients(project).enqueue()?.wait()?))
    }

    pub fn inspect_oauth(&self, target: Target) -> Reply<Review> {
        self.start(move |connection| Ok(connection.oauth()?.inspect(target).enqueue()?.wait()?))
    }

    pub fn begin_oauth(&self, request: Begin) -> Reply<Started> {
        self.start(move |connection| Ok(connection.oauth()?.begin(request).enqueue()?.wait()?))
    }

    pub fn finish_oauth(&self, request: Finish) -> Reply<Finished> {
        self.start(move |connection| Ok(connection.oauth()?.finish(request).enqueue()?.wait()?))
    }

    pub fn cancel_oauth(&self, id: ToolSignInId) -> Reply<()> {
        self.start(move |connection| Ok(connection.oauth()?.cancel(id).enqueue()?.wait()?))
    }

    pub fn manage_oauth(&self, request: Manage) -> Reply<Clients> {
        self.start(move |connection| Ok(connection.oauth()?.manage(request).enqueue()?.wait()?))
    }
}
