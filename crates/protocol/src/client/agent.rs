use serde::{Deserialize, Serialize};

use crate::capability::approvals::Decision;
use crate::capability::setup::ServerName;
use crate::model::{ApprovalId, ClientMessageId, SessionId};

/// Refused when `decision` doesn't answer what the request asks, as [`Decision::answers`] says, or the run that asked
/// doesn't take it, as [`Decision::allowed`] says. Answering again is refused, changing nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionDecide {
    pub id: SessionId,
    pub approval_id: ApprovalId,
    pub decision: Decision,
}

/// Queued while the agent is on a turn or has a prompt it hasn't taken, unless a compaction is queued already. Refused
/// with `Conflict` before the agent has had a turn, and with `InvalidRequest` for an agent that doesn't compact when
/// asked. `client_msg_id` names it, recorded or queued.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCompact {
    pub id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_msg_id: Option<ClientMessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeping: Option<String>,
}

/// `server` is as the run names it. It starts no run, and resolves once the run has been asked: what comes of it is
/// what the run then says of its servers. Sent again before the run has said anything of them since, it's asked once,
/// and for one the run says is starting, nothing is asked.
///
/// Refused, changing nothing, with `NotFound` for a server the run hasn't said it has, which Roundhouse's server is,
/// with `Conflict` for one turned off or unknown, or with no run going, and with `InvalidRequest` for a run that
/// doesn't claim `ToolServerReload` for one it's connected to, or `ToolServerReconnect` for one it isn't.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReloadToolServer {
    pub id: SessionId,
    pub server: ServerName,
}

/// The agent owns the goal. The reply acknowledges the change and the session feed carries the resulting state.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SessionGoal {
    pub id: SessionId,
    pub change: GoalChange,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum GoalChange {
    Start { objective: String, budget_tokens: Option<u64> },
    Pause { target: crate::capability::turns::GoalTarget },
    Resume { target: crate::capability::turns::GoalTarget },
    Budget { target: crate::capability::turns::GoalTarget, budget_tokens: Option<u64> },
    Clear { target: crate::capability::turns::GoalTarget },
}
