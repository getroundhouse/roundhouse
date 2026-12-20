use std::sync::Arc;

use protocol::client::tool_servers::ToolServerEdit;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{Project, RecordKey, Rev, ToolServer, ToolServerId};
use tokio::sync::watch;
use tracing::error;

use super::super::{Hub, off_thread};
use crate::tool_servers::{SentToolServers, ToolServerChange, ToolServerRemoved};

impl Hub {
    #[cfg(test)]
    pub(crate) async fn tool_server_add(
        &self,
        asked: protocol::client::tool_servers::ToolServerAdd,
    ) -> Result<ToolServer, ApiError> {
        let servers = Arc::clone(&self.tool_servers);
        Ok(self.announce_tool_server(off_thread(move || servers.add(asked)).await?))
    }

    pub(crate) async fn tool_server_edit(&self, asked: ToolServerEdit) -> Result<ToolServer, ApiError> {
        let servers = Arc::clone(&self.tool_servers);
        Ok(self.announce_tool_server(off_thread(move || servers.edit(asked)).await?))
    }

    pub(crate) async fn tool_server_remove(&self, id: ToolServerId) -> Result<ToolServer, ApiError> {
        let servers = Arc::clone(&self.tool_servers);
        let ToolServerRemoved { server, rev, projects } = off_thread(move || servers.remove(&id)).await?;
        self.announce_removed_server(server.id.clone(), rev);
        self.announce_projects(projects);
        Ok(server)
    }

    pub(in crate::hub) fn announce_removed_server(&self, id: ToolServerId, rev: Rev) {
        self.tool_sign_ins.in_doubt.settled(&id);
        self.notify(HubNotice::Removed { record: RecordKey::ToolServer { id }, rev });
    }

    pub(in super::super) async fn tidy_tool_servers(&self) {
        let servers = Arc::clone(&self.tool_servers);
        if let Err(e) = off_thread(move || servers.tidy()).await {
            error!(
                name: "tool_servers.tidy_failed",
                error = e.message,
                "Couldn't make the tool servers' files and the tool servers agree"
            );
        }
    }

    pub(crate) fn sent_tool_servers(&self) -> watch::Receiver<SentToolServers> {
        self.tool_servers.sent()
    }

    /// A client lists only the servers it holds of those a project's record names, so it's right whichever of the two
    /// it's told of first.
    pub(in crate::hub) fn announce_tool_server(&self, change: ToolServerChange) -> ToolServer {
        let ToolServerChange { server, changed, projects } = change;
        if changed {
            self.notify(HubNotice::ToolServer(server.clone()));
        }
        self.announce_projects(projects);
        server
    }

    /// Tells clients of each project whose list of tool servers changed.
    pub(super) fn announce_projects(&self, changed: Vec<Project>) {
        for project in changed {
            self.notify(HubNotice::Project(project));
        }
    }
}
