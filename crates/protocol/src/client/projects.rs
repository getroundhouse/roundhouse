//! Project summaries, names and repository membership.

use std::time::Duration;

use rrpc::{Error, Result};

use super::Outcome;
use super::github_repositories::{GithubRepositories, GithubRepositoryList, RepositoryOwners};
use super::records::{ProjectAdd, ProjectAddition, ProjectFolder, RepositoryStep};
pub use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AwsRole, ClientRequestId, ProjectId, Rev};

// A clone can take 30 minutes and one plan can clone several repositories.
const ADD_TIMEOUT: Duration = Duration::from_mins(60);
// Allow the worker to start and stop around the ten-second Git inspection.
const FOLDER_TIMEOUT: Duration = Duration::from_secs(30);

// Listing can page through several accounts, each with a separate GitHub request.
const GITHUB_TIMEOUT: Duration = Duration::from_mins(1);

/// In plan order. An inactive request has no steps.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectProgress {
    #[n(1)]
    pub steps: Vec<RepositoryStep>,
}

impl rrpc::Apply<Self> for ProjectProgress {
    fn apply(&mut self, next: Self, _: u64) -> Result<()> {
        *self = next;
        Ok(())
    }
}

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
    /// `None` from a hub that can save a role and doesn't list it.
    #[n(3)]
    pub aws: Option<ProjectAws>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectAws {
    /// `None` while AWS is off for the project.
    #[n(1)]
    pub role: Option<AwsRole>,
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
    #[rpc(timeout = GITHUB_TIMEOUT)]
    fn github_repositories(request: GithubRepositoryList) -> Query<Outcome<GithubRepositories>>;

    #[rpc(timeout = GITHUB_TIMEOUT)]
    fn repository_owners() -> Query<Outcome<RepositoryOwners>>;

    /// A preview only. The hub checks the folder again on add.
    #[rpc(timeout = FOLDER_TIMEOUT)]
    fn check_folder(path: String) -> Query<Outcome<ProjectFolder>>;

    /// The hub finishes an admitted add even if the connection closes. Retry the same plan with the same ID.
    #[rpc(timeout = ADD_TIMEOUT)]
    fn add(plan: ProjectAdd) -> Command<Outcome<ProjectAddition>>;

    #[subscription]
    fn progress(id: ClientRequestId) -> State<ProjectProgress, ProjectProgress>;

    /// True if the add was still running. Cleanup can continue and a commit already in progress can finish.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn cancel_add(id: ClientRequestId) -> Command<bool>;

    #[subscription]
    fn summaries() -> State<ProjectList, ProjectList>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: Rename) -> Command<RenameOutcome>;
}
