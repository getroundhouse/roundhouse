use serde::{Deserialize, Serialize};

use super::{ApprovalId, Seq};

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    #[n(1)]
    Claude,
    #[n(2)]
    Codex,
    #[n(3)]
    Antigravity,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

impl AgentKind {
    /// Every known kind, in the order they're offered.
    pub const ALL: [AgentKind; 3] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Antigravity];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Unknown => "unknown",
        }
    }

    pub fn executable(self) -> &'static str {
        if self == Self::Antigravity { "agy" } else { self.as_str() }
    }

    pub fn parse(name: &str) -> Option<AgentKind> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// What asking the agent to compact would do.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskingToCompact {
    #[n(1)]
    Now,
    /// Queues it, since the agent compacts only once its turn is done.
    #[n(2)]
    AfterTheTurn,
    /// Nothing more, since a compaction is queued already.
    #[n(3)]
    QueuedAlready,
    /// The hub refuses it, since the agent hasn't had a turn.
    #[n(4)]
    NothingToCompact,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenApproval {
    #[n(1)]
    pub seq: Seq,
    #[n(2)]
    pub approval_id: ApprovalId,
}
