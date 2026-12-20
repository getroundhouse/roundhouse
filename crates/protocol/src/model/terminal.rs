use serde::{Deserialize, Serialize};

use super::{Rev, TerminalId, WorkspaceId};

/// The hub keeps it in memory, and only while the worker says the shell runs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub id: TerminalId,
    pub workspace_id: WorkspaceId,
    /// When it opened, so every client shows a workspace's terminals in the same order.
    pub opened_at_ms: i64,
    pub rev: Rev,
}
