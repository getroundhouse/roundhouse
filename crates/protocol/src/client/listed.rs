use serde::{Deserialize, Serialize};

use crate::model::{Observation, Proposal, Records, ReferenceAsk, ReplyHeard, Rev, SessionId, Subagent, WorkspaceId};

/// Read at one moment. Sent as a subscription starts, and again whenever it has fallen behind, or, where the hub can't
/// list it again, its connection closes. Each copy in it replaces the client's, unless the client's is newer. One of
/// the level the client holds that's missing from it, and isn't newer than its revision, is gone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Listed {
    /// Every record but those of one session. Boxed, since it's the largest by far.
    Hub(Box<Records>),
    Session(SessionRecords),
    /// Queued before the reply to the `Subscribe`, so a client that has the reply with no `Listed::Workspace` before it
    /// knows the hub refused that workspace.
    Workspace(WorkspaceObservations),
    Reference(ReferenceObservations),
    /// A kind a newer hub lists, which this client skips.
    #[serde(other)]
    Unknown,
}

/// Read in one transaction, with the observations at the session's level read at the same moment.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRecords {
    pub session_id: SessionId,
    /// Oldest first.
    pub subagents: Vec<Subagent>,
    /// Oldest first.
    pub proposals: Vec<Proposal>,
    /// In no order, since each is read by its reply.
    pub replies_heard: Vec<ReplyHeard>,
    /// In no order. A kind it lacks is not known. Empty to a client of a version that reads none at it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<Observation>,
    /// The hub's newest revision when they were read.
    pub rev: Rev,
}

/// A kind it lacks is not known.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceObservations {
    pub workspace_id: WorkspaceId,
    /// In no order.
    pub observations: Vec<Observation>,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReferenceObservations {
    pub reference: ReferenceAsk,
    /// Empty until the hub has read it, which a client reads as not known.
    pub observations: Vec<Observation>,
    pub rev: Rev,
}
