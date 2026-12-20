//! The project names a client can read without opening a settings or repository list.

use rrpc::{Error, Result};

pub use crate::client_to_hub::RPC_TIMEOUT;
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
    /// The hub accepted the edit. Readers get the name from the records or project summaries.
    #[n(1)]
    Renamed,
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
}

impl Summary {
    pub fn by_name(&self, other: &Self) -> std::cmp::Ordering {
        (&self.name, &self.id).cmp(&(&other.name, &other.id))
    }
}

impl rrpc::Apply<Self> for ProjectList {
    fn validate(&self, through: u64) -> Result<()> {
        if self.through.get() != through {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, next: Self, through: u64) -> Result<()> {
        next.validate(through)?;
        *self = next;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

#[rrpc::service]
pub trait Projects {
    #[subscription]
    fn summaries() -> State<ProjectList, ProjectList>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: Rename) -> Command<RenameOutcome>;
}
