use serde::{Deserialize, Serialize};

use super::{Rev, TerminalId, WorkspaceId};

/// The hub keeps it in memory, and only while the worker says the shell runs.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    #[n(1)]
    pub id: TerminalId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    /// When it opened, so every client shows a workspace's terminals in the same order.
    #[n(3)]
    pub opened_at_ms: i64,
    #[n(4)]
    pub rev: Rev,
}
