use crate::capability::output::TodoList;
use crate::capability::setup::ToolServerState;
use crate::capability::turns::Goal;
use crate::model::{
    ApprovalId, ChatId, ContextUsage, ConversationCache, FollowId, MessageId, Observation, Observed, OpenQuestion,
    Proposal, ReplyHeard, Rev, Subagent, SubagentId, ToolUseId, WaitRead, WorkspaceId,
};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    #[n(1)]
    pub chat_id: ChatId,
    #[n(2)]
    pub rev: Rev,
    #[n(3)]
    pub subagents: Vec<Subagent>,
    #[n(4)]
    pub proposals: Vec<Proposal>,
    #[n(5)]
    pub open_questions: Vec<OpenQuestion>,
    #[n(6)]
    pub replies_heard: Vec<ReplyHeard>,
    #[n(7)]
    pub observations: Vec<Reading>,
    #[n(8)]
    pub starts: Vec<Start>,
}

/// A tool call ID identifies a start only within the chat that made the call.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    #[n(1)]
    pub call: ToolUseId,
    #[n(2)]
    pub target: Target,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    #[n(1)]
    Workspace(#[n(1)] WorkspaceId),
    #[n(2)]
    Chat(#[n(1)] ChatId),
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
pub enum Update {
    #[n(1)]
    Replace(#[n(1)] Snapshot),
    #[n(2)]
    Changed(#[n(1)] Change),
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
pub enum Change {
    #[n(1)]
    Subagent(#[n(1)] Subagent),
    #[n(2)]
    Proposal(#[n(1)] Box<Proposal>),
    #[n(3)]
    OpenQuestion(#[n(1)] OpenQuestion),
    #[n(4)]
    ReplyHeard(#[n(1)] ReplyHeard),
    #[n(5)]
    Observation(#[n(1)] Reading),
    #[n(6)]
    Removed {
        #[n(1)]
        chat_id: ChatId,
        #[n(2)]
        key: Removed,
        #[n(3)]
        rev: Rev,
    },
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum Removed {
    #[n(1)]
    Subagent(#[n(1)] SubagentId),
    #[n(2)]
    OpenQuestion(#[n(1)] ApprovalId),
    #[n(3)]
    ReplyHeard(#[n(1)] MessageId),
    #[n(4)]
    Context,
    #[n(5)]
    Goal,
    #[n(6)]
    Todos,
    #[n(7)]
    ToolServers,
    #[n(8)]
    Wait(#[n(1)] FollowId),
    #[n(9)]
    Cache,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    #[n(1)]
    pub(super) chat_id: ChatId,
    #[n(2)]
    pub(super) rev: Rev,
    #[n(3)]
    pub(super) value: Value,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    #[n(1)]
    Context(#[n(1)] Observed<ContextUsage>),
    #[n(2)]
    Goal(#[n(1)] Observed<Option<Goal>>),
    #[n(3)]
    Todos(#[n(1)] Observed<TodoList>),
    #[n(4)]
    ToolServers(#[n(1)] Observed<Vec<ToolServerState>>),
    #[n(5)]
    Wait(#[n(1)] FollowId, #[n(2)] Observed<WaitRead>),
    #[n(6)]
    Cache(#[n(1)] Observed<ConversationCache>),
}

impl TryFrom<Observation> for Reading {
    type Error = rrpc::Error;

    #[expect(clippy::wildcard_enum_match_arm, reason = "only observations listed at chat level belong here")]
    fn try_from(observation: Observation) -> rrpc::Result<Self> {
        let rev = observation.rev();
        let (chat_id, value) = match observation {
            Observation::ChatContext { chat_id, context, .. } => (chat_id, Value::Context(context)),
            Observation::ChatCache { chat_id, cache, .. } => (chat_id, Value::Cache(cache)),
            Observation::ChatGoal { chat_id, goal, .. } => (chat_id, Value::Goal(goal)),
            Observation::ChatTodos { chat_id, todos, .. } => (chat_id, Value::Todos(todos)),
            Observation::ChatToolServers { chat_id, servers, .. } => (chat_id, Value::ToolServers(servers)),
            Observation::WaitRead { chat_id, wait, read, .. } => (chat_id, Value::Wait(wait, read)),
            _ => return Err(rrpc::Error::Internal),
        };
        Ok(Self { chat_id, rev, value })
    }
}

impl From<Reading> for Observation {
    fn from(Reading { chat_id, rev, value }: Reading) -> Self {
        match value {
            Value::Context(context) => Self::ChatContext { chat_id, rev, context },
            Value::Cache(cache) => Self::ChatCache { chat_id, rev, cache },
            Value::Goal(goal) => Self::ChatGoal { chat_id, rev, goal },
            Value::Todos(todos) => Self::ChatTodos { chat_id, rev, todos },
            Value::ToolServers(servers) => Self::ChatToolServers { chat_id, rev, servers },
            Value::Wait(wait, read) => Self::WaitRead { chat_id, rev, wait, read },
        }
    }
}

impl Update {
    /// What a reader has seen through once it applies this.
    pub fn rev(&self) -> Rev {
        match self {
            Self::Replace(list) => list.rev,
            Self::Changed(change) => change.rev(),
        }
    }
}

impl Change {
    pub fn rev(&self) -> Rev {
        match self {
            Self::Subagent(record) => record.rev,
            Self::Proposal(record) => record.rev,
            Self::OpenQuestion(record) => record.rev,
            Self::ReplyHeard(record) => record.rev,
            Self::Observation(record) => record.rev,
            Self::Removed { rev, .. } => *rev,
        }
    }
}
