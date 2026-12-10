pub(crate) use carrying_on::{Asked, Disconnected, LeftAtWork, NextAsk};
pub(crate) use feed::Notices;
pub(crate) use followers::{Followed, Following};
pub(crate) use terminals::{Queued, Watcher};
pub use updates::UpdateFeed;

mod accounts;
mod agents;
mod attachments;
mod awake;
mod branches;
mod builds;
mod bundles;
mod carrying_on;
mod changes_watch;
mod children;
mod comments;
mod feed;
mod followers;
mod github_accounts;
mod github_apps;
mod github_observed;
mod github_reach;
pub(crate) mod github_reads;
mod github_sign_ins;
mod hub_settings;
mod instances;
mod logins;
mod new_workspace;
mod new_workspace_draft;
mod observations;
mod proposals;
mod pull_requests;
mod queues;
mod ready;
mod repo_links;
#[cfg(test)]
pub(crate) use repo_links::{linked_on_github, read_and_linked};
mod repo_source;
mod repo_urls;
mod repos;
mod sessions;
mod setup;
#[cfg(test)]
mod stand_in_workers;
mod stopping;
mod tellings;
mod terminals;
#[cfg(test)]
pub(crate) mod tests;
mod titles;
mod tool_servers;
mod tools;
mod updates;
mod waits;
mod wall_clock;
mod workers;
mod workspace_lines;
mod workspaces;
mod worktree;

mod coordinator;
#[cfg(any(test, feature = "testing"))]
mod in_memory;
#[cfg(test)]
mod in_memory_tests;
mod parts;
#[cfg(any(test, feature = "testing"))]
mod seeding;
#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub use coordinator::{Hub, WorkerOpener};
use coordinator::{new_id, off_thread};
pub(crate) use dirs::HubDirs;
#[cfg(any(test, feature = "testing"))]
pub use in_memory::InMemoryHub;
#[cfg(test)]
pub(crate) use observations::{
    AccountIdentity, Referenced, ReleaseOffered, WaitKey, WaitRead, WorkspaceBranches, WorkspaceChanges,
    WorkspaceLines, WorkspacePullRequest, WorkspacePullRequestDetail, WorkspaceRepositoryUnseen, WorkspaceWorkerBuild,
};
pub(crate) use observations::{
    GithubAppBot, GithubAppSaid, GithubProfile, GithubRepository, GithubUsername, InstalledOn, Keeper, Kind,
    Observations, RepositoryReach, RepositoryUnlinked, SessionCache, SessionContext, SessionKey, SessionTodos,
    SessionToolServers,
};

mod devices;
mod dirs;
