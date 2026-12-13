//! A tool server added to one project, which alone has it.

use serde::{Deserialize, Serialize};

use super::tool_servers::ToolServerAdd;
use crate::model::ProjectId;

/// Adds a server to `project`, which alone has it. It's checked and saved as
/// [`ToolServerToCheck::AddToProject`](super::tool_server_checks::ToolServerToCheck), a kind a hub from before projects
/// had theirs refuses. So a server meant for one project is never added to every project, which is what such a hub
/// would make of a project named in a field it doesn't read.
///
/// Refused as [`ToolServerAdd`] says, and with `NotFound` when the hub has no such project. Sending the same `id` again
/// answers with that server's record, and leaves it in the project it was added to.
///
/// *Not built:* a client that sends it, as `docs/decisions/project-tool-servers.md` says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProjectToolServerAdd {
    pub project: ProjectId,
    pub add: ToolServerAdd,
}
