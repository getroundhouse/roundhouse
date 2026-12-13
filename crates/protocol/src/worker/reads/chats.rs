use serde::{Deserialize, Serialize};

use crate::capability::approvals::Access;
use crate::capability::asking::Question;
use crate::event::TaskKind;
use crate::model::{
    AgentKind, ApprovalId, ClientMessageId, FollowId, FollowUntil, ProposalId, Proposed, ResponseSummary,
    RevisionNumber, Seq, SessionId, StartedBy, Title, WorkspaceId,
};
use crate::prompt::PromptFrom;

pub const MOST_TURNS: u32 = 20;
pub const MOST_CALL_CHARS: usize = 200;
pub const MOST_FAILURE_CHARS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadChat {
    pub chat: SessionId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TranscriptWindow {
    pub chat: SessionId,
    pub turns: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Seq>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadTranscript {
    #[serde(flatten)]
    pub window: TranscriptWindow,
    pub passages: bool,
}

/// A distinct request so an older hub cannot silently ignore the filter and return the whole conversation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(transparent)]
pub struct ReadPrompts(pub TranscriptWindow);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatStanding {
    pub chat: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "Title::deserialize_optional")]
    pub title: Option<Title>,
    pub agent: AgentKind,
    pub status: ChatStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at_ms: Option<i64>,
    pub queue_held: bool,
    pub resumes_on_tasks_end: bool,
    pub cancelled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub background: Vec<TaskKind>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatSummary {
    pub standing: ChatStanding,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<WaitKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<ProposalAt>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatStatus {
    Working,
    Idle,
    Waiting,
    Failed,
    Closed,
    #[serde(other)]
    Unknown,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    Command,
    Change,
    Fetch,
    Tool,
    Other,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WaitKind {
    Questions,
    Plan,
    Call {
        call: CallKind,
    },
    Network,
    Access,
    Server,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProposalAt {
    pub proposal: ProposalId,
    pub revision: RevisionNumber,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PendingRead {
    pub at: ProposalAt,
    pub proposed: Proposed,
    pub changed: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<(RevisionNumber, ResponseSummary)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatRead {
    pub workspace: WorkspaceId,
    pub standing: ChatStanding,
    pub started_by: StartedBy,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<ApprovalRead>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proposals: Vec<PendingRead>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued: Vec<QueuedRead>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<FollowRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureRead>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalRead {
    Questions {
        id: ApprovalId,
        questions: Vec<Question>,
    },
    Plan {
        plan: String,
        file: Option<String>,
    },
    Call {
        call: CallKind,
        what: String,
    },
    Network {
        host: String,
    },
    Access {
        access: Vec<Access>,
    },
    Server {
        server: String,
        message: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QueuedRead {
    pub id: ClientMessageId,
    pub from: PromptFrom,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    pub compaction: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FollowRead {
    pub follow: FollowId,
    pub target: FollowTarget,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FollowTarget {
    PullRequests {
        numbers: Vec<u64>,
        until: FollowUntil,
        deadline_ms: Option<i64>,
    },
    Start {
        workspace: WorkspaceId,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FailureRead {
    pub kind: FailureKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    pub interrupted: bool,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    TurnError,
    RequestFailed,
    AgentExited,
    StartFailed,
    AgentStopped,
    WorkerLost,
    HubRestart,
    NoAccount,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TranscriptRead {
    pub chat: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "Title::deserialize_optional")]
    pub title: Option<Title>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<TurnRead>,
    pub earlier: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TurnRead {
    pub end: TurnEnd,
    pub end_seq: Option<Seq>,
    /// Exclusive upper bound for reading this prompt's exchange, even on a page that splits the turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_before: Option<Seq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartRead>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnEnd {
    Success,
    Cancelled,
    Error,
    NotRecorded,
    AfterWindow,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PartRead {
    pub seq: Seq,
    pub at_ms: i64,
    pub content: PartContent,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PartContent {
    Prompt {
        from: PromptFrom,
        text: String,
        files: Vec<String>,
    },
    OwnTurn {
        reason: OwnReason,
        tasks: Vec<TaskKind>,
    },
    Passage {
        text: String,
    },
    Reply {
        text: String,
    },
    TurnError {
        text: String,
    },
    RequestFailed {
        text: String,
    },
    #[serde(other)]
    Unknown,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OwnReason {
    TaskEnded,
    Scheduled,
    Goal,
    SubagentMessage,
    AfterCompaction,
    ServerFailed,
    #[serde(other)]
    Unknown,
}
