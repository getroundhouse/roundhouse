use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use super::calls::call::LineRange;
use crate::event::EndedTask;
use crate::model::{BranchName, CommitId, MessageId, Place};

area! { "a turn";
    /// The agent stops what it's running, drops each prompt it hadn't taken, resolves each open request as cancelled,
    /// ends the turn once, as cancelled, and takes the next prompt, in the same process where it can. It reports each
    /// background task the cancel stopped, as [`Cancel::stops`] says.
    Cancel => 1 cancel: Cancel,
    Endings => 2 endings: Claimed,
    /// A turn's end says how many tokens its own requests took, its subagents' left out.
    Tokens => 3 tokens: Claimed,
    /// A turn's end says what the conversation has cost so far, in US dollars, across every launch, as the agent works
    /// it out from its model's prices. The hub works out a turn's own cost from the total before it.
    Cost => 4 cost: Claimed,
    /// The agent starts turns by itself, with no prompt, and says why as one starts, when it can tell then.
    OwnTurns => 5 own_turns: Claimed,
    /// The agent works toward a chat's goal across turns, starting them by itself, and reports the goal whenever it
    /// changes. It accepts a new goal, pause, resume, a change of token budget and clearing the goal.
    Goals => 6 goals: Claimed,
    /// A turn can review changes rather than make them. The hub records the request before it's sent, and the agent
    /// takes or drops it, as it does a prompt. The review is the turn's reply.
    Reviews => 7 reviews: Claimed,
    /// A review's findings are reported beside its reply.
    ReviewFindings => 8 review_findings: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancel {
    #[n(1)]
    pub stops: CancelStops,
}

/// A client says it before the person cancels.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CancelStops {
    /// Background tasks carry on, and the adapter stops them one at a time when asked.
    #[n(1)]
    Nothing,
    /// Every background task too, subagents' included.
    #[n(2)]
    Tasks,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    Done,
    Cancelled,
    Refused,
    /// One of the agent's requests to its model failed, as the failure before it says.
    RequestFailed,
    /// The conversation no longer fits the model's context, and compacting didn't make room.
    ContextFull,
    ReplyTooLong,
    Blocked,
    /// The most requests the agent makes in a turn.
    StepLimit,
    OverBudget,
    Hook,
    /// The reply didn't match the schema asked for.
    NotStructured,
    #[serde(other)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum OwnTurn {
    #[n(1)]
    TaskEnded {
        /// In the order it heard.
        #[n(1)]
        ended: Vec<EndedTask>,
    },
    #[n(2)]
    Scheduled,
    #[n(3)]
    Goal,
    #[n(4)]
    SubagentMessage,
    #[n(5)]
    AfterCompaction,
    #[n(6)]
    ServerFailed,
    #[serde(other)]
    #[n(7)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    /// The final reply in the turn that blocked this goal, when the agent identifies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub reply: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub created_at: Option<i64>,
    #[n(3)]
    pub objective: String,
    #[n(4)]
    pub status: GoalStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub budget_tokens: Option<u64>,
    #[serde(default)]
    #[n(6)]
    pub used_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub used_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(8)]
    pub turns: Option<u32>,
    /// Where the chat says the agent is blocked, and shows the goal's card. Added by the hub once `reply` is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(9)]
    pub blocked_at: Option<Place>,
}

/// What happened to a specific request for help. The wait is wall time, separate from the agent's working time.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoalResolution {
    #[n(1)]
    pub action: GoalAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub wait_ms: Option<u64>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalAction {
    #[n(1)]
    Resumed,
    #[n(2)]
    Cleared,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// What the agent achieved and spent, kept in the transcript after the chat moves on to another goal.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GoalMet {
    #[n(1)]
    pub objective: String,
    #[n(2)]
    pub used_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub budget_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub used_seconds: Option<u64>,
}

impl From<&Goal> for GoalMet {
    fn from(goal: &Goal) -> Self {
        Self {
            objective: goal.objective.clone(),
            used_tokens: goal.used_tokens,
            budget_tokens: goal.budget_tokens,
            used_seconds: goal.used_seconds,
        }
    }
}

/// A control applies to the goal the person saw. A replacement can be created in the same second.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GoalTarget {
    #[n(1)]
    pub created_at: Option<i64>,
    #[n(2)]
    pub objective: String,
    #[n(3)]
    pub status: GoalStatus,
}

impl Goal {
    /// Usage and the link to a reply can arrive separately without changing what a control applies to.
    pub fn same_target(&self, other: &Self) -> bool {
        self.created_at == other.created_at && self.status == other.status && self.objective == other.objective
    }

    pub fn target(&self) -> GoalTarget {
        GoalTarget { created_at: self.created_at, objective: self.objective.clone(), status: self.status }
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    #[n(1)]
    Proposed,
    #[n(2)]
    Active,
    #[n(3)]
    Paused,
    #[n(4)]
    Blocked,
    /// The account's limits stopped it until they reset.
    #[n(5)]
    Limited,
    #[n(6)]
    OverBudget,
    #[n(7)]
    Met,
    #[serde(other)]
    #[n(8)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "reviews", rename_all = "snake_case")]
pub enum ReviewTarget {
    Uncommitted,
    Branch { against: BranchName },
    Commit { commit: CommitId },
    Described { instructions: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<LineRange>,
    /// From 0, which matters most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_percent: Option<u8>,
}
