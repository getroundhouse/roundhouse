//! Which tool servers a project has is checked under the servers' lock, as a server's name is, since two servers of
//! one project need names agents tell apart.

use protocol::client::ApiError;
use protocol::model::{Project, ProjectId, Rev, ToolServerId, ToolServerName};

use super::ToolServers;
use super::servers::gone;
use crate::store::{Deleted, InProjects};

/// Which projects have a server that's added to `project`, or to none, which a client that manages the hub's servers
/// in one place asks for.
fn of_one_added_to(project: Option<&ProjectId>) -> InProjects {
    project.map_or(InProjects::Every, |project| InProjects::only([project.clone()]))
}

impl ToolServers {
    /// Hold the same lock as edits and renewals until the deleted project's keys are gone
    /// and the remaining workers' connections are published.
    pub(crate) fn delete_project(&self, id: &ProjectId, expected: Rev) -> Result<(Project, Deleted, Rev), ApiError> {
        self.changing(|files| {
            files.unname(|| {
                let (project, mut gone, rev) = self.store.delete_project(id, expected)?;
                let unneeded = std::mem::take(&mut gone.server_files);
                Ok(((project, gone, rev), unneeded))
            })
        })
    }

    /// Refused as a server the hub hasn't is, unless `project` has it.
    pub(crate) fn of_project(&self, id: &ToolServerId, project: &ProjectId) -> Result<(), ApiError> {
        let theirs = self.store.tool_server_in_projects(id)?.is_some_and(|(_, projects)| projects.has(project));
        if theirs { Ok(()) } else { Err(gone(id).into()) }
    }

    /// Refused unless the server `id` can be added to `project` called `name`: the project is this hub's, and the name
    /// is [`free`](ToolServers::free) in it. One added without a project is in every project, so its name is free in each.
    pub(super) fn free_in(
        &self,
        name: &ToolServerName,
        id: &ToolServerId,
        project: Option<&ProjectId>,
    ) -> Result<(), ApiError> {
        if let Some(project) = project {
            self.store.get_project(project)?;
        }
        self.free(name, id, &of_one_added_to(project))
    }
}
