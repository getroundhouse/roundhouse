//! The project names a client can read without opening a settings or repository list.

use std::collections::HashMap;
use std::time::Duration;

use rrpc::{Error, Result};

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

impl rrpc::Apply<Change> for ProjectList {
    fn validate(&self, through: u64) -> Result<()> {
        if self.through.get() != through || self.projects.iter().any(|row| row.revision > self.through) {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: Change, through: u64) -> Result<()> {
        if change.through.get() != through {
            return Err(Error::Malformed);
        }
        if change.through == self.through {
            return Ok(());
        }
        let mut rows: HashMap<_, _> = self.projects.drain(..).map(|row| (row.id.clone(), row)).collect();
        for edit in std::iter::once(change.first).chain(change.rest) {
            match edit {
                Edit::Replace(row) => {
                    if row.revision > change.through {
                        return Err(Error::Malformed);
                    }
                    // Even a row absent after a removal is covered by the previous list.
                    if row.revision > self.through {
                        rows.insert(row.id.clone(), row);
                    }
                }
                Edit::Removed(id) => {
                    rows.remove(&id);
                }
            }
        }
        self.projects.extend(rows.into_values());
        self.projects.sort_by(Summary::by_name);
        self.through = change.through;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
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
