use super::HubNotice;
use super::listed::SessionRecords;
use crate::capability::output::TodoList;
use crate::capability::setup::ToolServerState;
use crate::capability::turns::Goal;
use crate::model::{
    ApprovalId, ContextUsage, FollowId, MessageId, Observation, ObservationKey, Observed, OpenQuestion, Proposal,
    RecordKey, ReplyHeard, Rev, SessionId, Subagent, SubagentId, WaitRead,
};

#[rrpc::service]
pub trait ChatRecords {
    /// Each watch starts with a fresh list, even if the hub restored an older database.
    #[subscription]
    fn current(session: SessionId) -> Live<Snapshot, Update>;
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
pub struct Snapshot {
    #[n(1)]
    pub session_id: SessionId,
    #[n(2)]
    pub rev: Rev,
    #[n(3)]
    subagents: Vec<Subagent>,
    #[n(4)]
    proposals: Vec<Proposal>,
    #[n(5)]
    open_questions: Vec<OpenQuestion>,
    #[n(6)]
    replies_heard: Vec<ReplyHeard>,
    #[n(7)]
    observations: Vec<Reading>,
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
        session_id: SessionId,
        #[n(2)]
        key: Removed,
        #[n(3)]
        rev: Rev,
    },
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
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
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
pub struct Reading {
    #[n(1)]
    session_id: SessionId,
    #[n(2)]
    rev: Rev,
    #[n(3)]
    value: Value,
}

#[rrpc::message]
#[derive(Debug, PartialEq)]
enum Value {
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
}

impl TryFrom<SessionRecords> for Snapshot {
    type Error = rrpc::Error;

    fn try_from(records: SessionRecords) -> rrpc::Result<Self> {
        let SessionRecords { session_id, rev, subagents, proposals, open_questions, replies_heard, observations } =
            records;
        let observations = observations.into_iter().map(Reading::try_from).collect::<rrpc::Result<_>>()?;
        Ok(Self { session_id, rev, subagents, proposals, open_questions, replies_heard, observations })
    }
}

impl From<Snapshot> for SessionRecords {
    fn from(snapshot: Snapshot) -> Self {
        let Snapshot { session_id, rev, subagents, proposals, open_questions, replies_heard, observations } = snapshot;
        let observations = observations.into_iter().map(Into::into).collect();
        Self { session_id, subagents, proposals, open_questions, replies_heard, observations, rev }
    }
}

impl TryFrom<Observation> for Reading {
    type Error = rrpc::Error;

    #[expect(clippy::wildcard_enum_match_arm, reason = "only observations listed at session level belong here")]
    fn try_from(observation: Observation) -> rrpc::Result<Self> {
        let rev = observation.rev();
        let (session_id, value) = match observation {
            Observation::SessionContext { session_id, context, .. } => (session_id, Value::Context(context)),
            Observation::SessionGoal { session_id, goal, .. } => (session_id, Value::Goal(goal)),
            Observation::SessionTodos { session_id, todos, .. } => (session_id, Value::Todos(todos)),
            Observation::SessionToolServers { session_id, servers, .. } => (session_id, Value::ToolServers(servers)),
            Observation::WaitRead { session_id, wait, read, .. } => (session_id, Value::Wait(wait, read)),
            _ => return Err(rrpc::Error::Internal),
        };
        Ok(Self { session_id, rev, value })
    }
}

impl From<Reading> for Observation {
    fn from(Reading { session_id, rev, value }: Reading) -> Self {
        match value {
            Value::Context(context) => Self::SessionContext { session_id, rev, context },
            Value::Goal(goal) => Self::SessionGoal { session_id, rev, goal },
            Value::Todos(todos) => Self::SessionTodos { session_id, rev, todos },
            Value::ToolServers(servers) => Self::SessionToolServers { session_id, rev, servers },
            Value::Wait(wait, read) => Self::WaitRead { session_id, rev, wait, read },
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

impl TryFrom<HubNotice> for Change {
    type Error = rrpc::Error;

    #[expect(clippy::wildcard_enum_match_arm, reason = "reject notices outside the session level")]
    fn try_from(notice: HubNotice) -> rrpc::Result<Self> {
        Ok(match notice {
            HubNotice::Subagent(record) => Self::Subagent(record),
            HubNotice::Proposal(record) => Self::Proposal(Box::new(record)),
            HubNotice::OpenQuestion(record) => Self::OpenQuestion(record),
            HubNotice::ReplyHeard(record) => Self::ReplyHeard(record),
            HubNotice::Observation(record) => Self::Observation(record.try_into()?),
            HubNotice::Removed { record, rev } => {
                let (session_id, key) = match record {
                    RecordKey::OpenQuestion { session_id, question_id } => {
                        (session_id, Removed::OpenQuestion(question_id))
                    }
                    RecordKey::Subagent { session_id, subagent } => (session_id, Removed::Subagent(subagent)),
                    RecordKey::ReplyHeard { session_id, message } => (session_id, Removed::ReplyHeard(message)),
                    _ => return Err(rrpc::Error::Internal),
                };
                Self::Removed { session_id, key, rev }
            }
            HubNotice::ObservationRemoved { observation, rev } => {
                let (session_id, key) = match observation {
                    ObservationKey::SessionContext { session_id } => (session_id, Removed::Context),
                    ObservationKey::SessionGoal { session_id } => (session_id, Removed::Goal),
                    ObservationKey::SessionTodos { session_id } => (session_id, Removed::Todos),
                    ObservationKey::SessionToolServers { session_id } => (session_id, Removed::ToolServers),
                    ObservationKey::WaitRead { session_id, wait } => (session_id, Removed::Wait(wait)),
                    _ => return Err(rrpc::Error::Internal),
                };
                Self::Removed { session_id, key, rev }
            }
            _ => return Err(rrpc::Error::Internal),
        })
    }
}

impl From<Change> for HubNotice {
    fn from(change: Change) -> Self {
        match change {
            Change::Subagent(record) => Self::Subagent(record),
            Change::Proposal(record) => Self::Proposal(*record),
            Change::OpenQuestion(record) => Self::OpenQuestion(record),
            Change::ReplyHeard(record) => Self::ReplyHeard(record),
            Change::Observation(record) => Self::Observation(record.into()),
            Change::Removed { session_id, key, rev } => {
                let observation = match key {
                    Removed::Subagent(subagent) => {
                        return Self::Removed { record: RecordKey::Subagent { session_id, subagent }, rev };
                    }
                    Removed::OpenQuestion(question_id) => {
                        return Self::Removed { record: RecordKey::OpenQuestion { session_id, question_id }, rev };
                    }
                    Removed::ReplyHeard(message) => {
                        return Self::Removed { record: RecordKey::ReplyHeard { session_id, message }, rev };
                    }
                    Removed::Context => ObservationKey::SessionContext { session_id },
                    Removed::Goal => ObservationKey::SessionGoal { session_id },
                    Removed::Todos => ObservationKey::SessionTodos { session_id },
                    Removed::ToolServers => ObservationKey::SessionToolServers { session_id },
                    Removed::Wait(wait) => ObservationKey::WaitRead { session_id, wait },
                };
                Self::ObservationRemoved { observation, rev }
            }
        }
    }
}
