//! The project names a client can read without opening a settings or repository list.

use std::time::Duration;

use crate::model::{ProjectId, Rev};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub name: String,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameOutcome {
    #[n(1)]
    Renamed {
        #[n(1)]
        name: String,
    },
    #[n(2)]
    ProjectMissing,
    #[n(3)]
    EmptyName,
    #[n(4)]
    ControlCharacter,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectList {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub projects: Vec<Summary>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    #[n(1)]
    pub id: ProjectId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub revision: Rev,
}

impl Summary {
    pub fn by_name(&self, other: &Self) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub first: Edit,
    #[n(3)]
    pub rest: Vec<Edit>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    #[n(1)]
    Replace(#[n(1)] Summary),
    #[n(2)]
    Removed(#[n(1)] ProjectId),
}

// A rename needs only the local writer and a short reply.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

#[rrpc::service]
pub trait Projects {
    #[subscription]
    fn summaries() -> State<ProjectList, Change>;

    #[rpc(timeout = RPC_TIMEOUT, retry = deduplicated)]
    fn rename(request: Rename) -> Command<RenameOutcome>;
}
