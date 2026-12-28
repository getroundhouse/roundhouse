//! One store for every kind, with a table and a version for each in the cache file, so a build that changes one kind's
//! form empties only that kind.

mod changes;
mod failing;
mod file;
mod github_kinds;
mod hub_kinds;
mod keepers;
mod keeping;
mod kept;
mod kind;
mod kinds;
mod levels;
#[cfg(any(test, feature = "testing"))]
mod seeding;
mod subjects;
mod tables;
#[cfg(test)]
mod tests;
mod worker_word;
mod workspace_kinds;
mod writer;

pub(super) use changes::Changing;
pub(crate) use file::PART;
pub(crate) use github_kinds::{
    GithubAppBot, GithubAppSaid, GithubOwnerPicture, GithubProfile, GithubRepository, GithubUsername, InstalledOn,
    RepositoryReach, RepositoryUnlinked,
};
pub(crate) use hub_kinds::{ProviderDeclared, ProviderImages};
pub(crate) use keepers::Keeper;
pub(crate) use kept::Observations;
pub(crate) use kinds::{
    AccountIdentity, AccountLimits, Kind, ModelCatalog, Referenced, SessionCache, SessionContext, SessionGoal,
    SessionKey, SessionTodos, SessionToolServers, WaitKey, WaitRead, WorkspaceChanges, WorkspaceLines,
    WorkspacePullRequest, WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
#[cfg(test)]
pub(crate) use subjects::ChildWorktreeKey;
pub(crate) use worker_word::WorkerWord;
#[cfg(test)]
pub(crate) use workspace_kinds::ChildWorktreeBranches;
pub(crate) use workspace_kinds::{WorkspaceBranches, WorkspaceWorkerBuild};
