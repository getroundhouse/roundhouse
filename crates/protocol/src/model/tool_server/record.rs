use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::{ToolServerAuth, ToolServerName, ToolServerUrl};
use crate::model::{Rev, ToolServerId};

/// The hub's, whichever projects have it, which each project's record says. What it knows the person by, such as a
/// key, is in a file of the hub's, never on the record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToolServer {
    pub id: ToolServerId,
    /// No two servers that one project has share what agents call it.
    pub name: ToolServerName,
    /// Two servers can have the same, as for two accounts at it.
    pub url: ToolServerUrl,
    pub auth: ToolServerAuth,
    pub rev: Rev,
}

impl ToolServer {
    pub fn by_name(&self, other: &ToolServer) -> Ordering {
        let lowercase = |server: &ToolServer| server.name.as_str().to_lowercase();
        lowercase(self).cmp(&lowercase(other)).then_with(|| self.id.cmp(&other.id))
    }
}
