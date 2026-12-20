use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{ProjectId, ToolServerId, WorkspaceId};

use super::super::{Hub, off_thread};

impl Hub {
    /// The project of `workspace_id`, whose worker asks about `server`. Refused with `NotFound` unless that project
    /// has the server, so a worker changes nothing of another project's server and is sent nothing of it.
    pub(crate) async fn project_with(
        &self,
        workspace_id: &WorkspaceId,
        server: &ToolServerId,
    ) -> Result<ProjectId, ApiError> {
        let project = self.workspace(workspace_id).await?.project_id;
        let (servers, id, has_it) = (Arc::clone(&self.tool_servers), server.clone(), project.clone());
        off_thread(move || servers.of_project(&id, &has_it)).await?;
        Ok(project)
    }
}
