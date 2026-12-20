use serde::{Deserialize, Serialize};

use crate::model::{
    Account, ConfiguredProvider, DiffComment, GithubAccount, GithubApp, GithubSignIn, HubSettings, HubUpdate,
    ModelList, NewWorkspaceDraft, Observation, ObservationKey, OpenQuestion, Project, Proposal, Record, RecordKey,
    ReplyHeard, Repository, Rev, Session, Subagent, Terminal, ToolServer, Workspace,
};

/// Carries the whole record and its revision, so a client only ever replaces its copy with a newer one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "notice", rename_all = "snake_case")]
pub enum HubNotice {
    #[serde(rename = "repo")]
    Project(Project),
    Repository(Repository),
    Workspace(Workspace),
    Session(Session),
    Comment(DiffComment),
    HubSettings(HubSettings),
    Account(Account),
    NewWorkspaceDraft(NewWorkspaceDraft),
    /// A client keeps those of the sessions it's showing, which each session's level lists.
    Subagent(Subagent),
    GithubAccount(GithubAccount),
    GithubSignIn(GithubSignIn),
    GithubApp(GithubApp),
    ToolServer(ToolServer),
    /// Sent as a terminal changes, and for each one a hub that kept its workers learns of as it starts. One that ended
    /// or closed is `Removed`.
    Terminal(Terminal),
    /// Sent as a list changes, and as the hub begins or finishes asking. One the hub let go of is `Removed`.
    ModelList(ModelList),
    /// A client keeps those of the sessions it's showing.
    Proposal(Proposal),
    /// A client keeps those of the sessions it's showing.
    OpenQuestion(OpenQuestion),
    ReplyHeard(ReplyHeard),
    Provider(ConfiguredProvider),
    HubUpdate(HubUpdate),
    Removed {
        record: RecordKey,
        rev: Rev,
    },
    Observation(Observation),
    ObservationRemoved {
        observation: ObservationKey,
        rev: Rev,
    },
    /// This client missed some. It lists everything again, and the subagents, proposals and replies heard of each
    /// session it's showing, which aren't among everything.
    Resync,
    #[serde(other)]
    Unknown,
}

/// A notice of a record, its copy or its removal, so whoever follows the feed handles every kind at once.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "made from a notice and taken apart straight away, so its size costs nothing"
)]
pub enum RecordNotice {
    /// A copy of the record.
    Copy(Record),
    /// The record is gone, as of `rev`.
    Removed { record: RecordKey, rev: Rev },
}

impl RecordNotice {
    pub fn key(&self) -> RecordKey {
        match self {
            RecordNotice::Copy(record) => record.key(),
            RecordNotice::Removed { record, .. } => record.clone(),
        }
    }

    pub fn rev(&self) -> Rev {
        match self {
            RecordNotice::Copy(record) => record.rev(),
            RecordNotice::Removed { rev, .. } => *rev,
        }
    }
}

impl TryFrom<HubNotice> for RecordNotice {
    type Error = HubNotice;

    fn try_from(notice: HubNotice) -> Result<Self, HubNotice> {
        let record = match notice {
            HubNotice::Project(project) => Record::Project(project),
            HubNotice::Repository(repository) => Record::Repository(repository),
            HubNotice::Workspace(workspace) => Record::Workspace(workspace),
            HubNotice::Session(session) => Record::Session(session),
            HubNotice::Comment(comment) => Record::Comment(comment),
            HubNotice::HubSettings(settings) => Record::HubSettings(settings),
            HubNotice::Account(account) => Record::Account(account),
            HubNotice::NewWorkspaceDraft(draft) => Record::NewWorkspaceDraft(draft),
            HubNotice::Subagent(subagent) => Record::Subagent(subagent),
            HubNotice::GithubAccount(account) => Record::GithubAccount(account),
            HubNotice::GithubSignIn(sign_in) => Record::GithubSignIn(sign_in),
            HubNotice::GithubApp(app) => Record::GithubApp(app),
            HubNotice::ToolServer(server) => Record::ToolServer(server),
            HubNotice::Terminal(terminal) => Record::Terminal(terminal),
            HubNotice::ModelList(list) => Record::ModelList(list),
            HubNotice::Proposal(proposal) => Record::Proposal(proposal),
            HubNotice::OpenQuestion(q) => Record::OpenQuestion(q),
            HubNotice::ReplyHeard(heard) => Record::ReplyHeard(heard),
            HubNotice::Provider(p) => Record::Provider(p),
            HubNotice::HubUpdate(update) => Record::HubUpdate(update),
            HubNotice::Removed { record, rev } => return Ok(RecordNotice::Removed { record, rev }),
            HubNotice::Observation(_)
            | HubNotice::ObservationRemoved { .. }
            | HubNotice::Resync
            | HubNotice::Unknown => return Err(notice),
        };
        Ok(RecordNotice::Copy(record))
    }
}

impl From<Record> for HubNotice {
    fn from(record: Record) -> Self {
        match record {
            Record::Project(project) => HubNotice::Project(project),
            Record::Repository(repository) => HubNotice::Repository(repository),
            Record::Workspace(workspace) => HubNotice::Workspace(workspace),
            Record::Session(session) => HubNotice::Session(session),
            Record::Comment(comment) => HubNotice::Comment(comment),
            Record::HubSettings(settings) => HubNotice::HubSettings(settings),
            Record::Account(account) => HubNotice::Account(account),
            Record::NewWorkspaceDraft(draft) => HubNotice::NewWorkspaceDraft(draft),
            Record::Subagent(subagent) => HubNotice::Subagent(subagent),
            Record::GithubAccount(account) => HubNotice::GithubAccount(account),
            Record::GithubSignIn(sign_in) => HubNotice::GithubSignIn(sign_in),
            Record::GithubApp(app) => HubNotice::GithubApp(app),
            Record::ToolServer(server) => HubNotice::ToolServer(server),
            Record::Terminal(terminal) => HubNotice::Terminal(terminal),
            Record::ModelList(list) => HubNotice::ModelList(list),
            Record::Proposal(proposal) => HubNotice::Proposal(proposal),
            Record::OpenQuestion(q) => HubNotice::OpenQuestion(q),
            Record::ReplyHeard(heard) => HubNotice::ReplyHeard(heard),
            Record::Provider(p) => HubNotice::Provider(p),
            Record::HubUpdate(update) => HubNotice::HubUpdate(update),
        }
    }
}

impl From<RecordNotice> for HubNotice {
    fn from(notice: RecordNotice) -> Self {
        match notice {
            RecordNotice::Copy(record) => record.into(),
            RecordNotice::Removed { record, rev } => HubNotice::Removed { record, rev },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "made from a notice and taken apart straight away, so its size costs nothing"
)]
pub enum ObservationNotice {
    /// A copy of the observation.
    Copy(Observation),
    /// The observation is gone, as of `rev`.
    Removed { observation: ObservationKey, rev: Rev },
}

impl ObservationNotice {
    pub fn key(&self) -> ObservationKey {
        match self {
            ObservationNotice::Copy(observation) => observation.key(),
            ObservationNotice::Removed { observation, .. } => observation.clone(),
        }
    }

    pub fn rev(&self) -> Rev {
        match self {
            ObservationNotice::Copy(observation) => observation.rev(),
            ObservationNotice::Removed { rev, .. } => *rev,
        }
    }
}

impl TryFrom<HubNotice> for ObservationNotice {
    type Error = HubNotice;

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "picks out `Observation` and `ObservationRemoved`, and every other notice is handed back the same"
    )]
    fn try_from(notice: HubNotice) -> Result<Self, HubNotice> {
        match notice {
            HubNotice::Observation(observation) => Ok(ObservationNotice::Copy(observation)),
            HubNotice::ObservationRemoved { observation, rev } => Ok(ObservationNotice::Removed { observation, rev }),
            _ => Err(notice),
        }
    }
}

impl From<ObservationNotice> for HubNotice {
    fn from(notice: ObservationNotice) -> Self {
        match notice {
            ObservationNotice::Copy(observation) => HubNotice::Observation(observation),
            ObservationNotice::Removed { observation, rev } => HubNotice::ObservationRemoved { observation, rev },
        }
    }
}
