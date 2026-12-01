//! A hub owns state and serves the platform API. It doesn't do the work itself: workers do, and
//! providers say where they run.

#![warn(clippy::wildcard_enum_match_arm)]
// Proving a request's future is `Send` goes through the futures of every request a hub answers, and into iroh's, which the
// hub binds as a request makes a ticket or a pairing link. That is deeper than the default 128 allows.
#![recursion_limit = "256"]

mod attachment_files;
mod cache_file;
mod calls;
mod child_process;
mod error;
mod frames;
mod gh;
mod github_cache;
mod github_logins;
mod hub;
mod jobs;
mod lasting;
mod listener;
mod login_files;
mod logins;
mod machine_environment;
mod names;
mod pasted_token;
mod provider_link;
mod provider_set;
mod run;
mod server;
mod session;
mod spans;
mod ssh;
pub mod store;
mod terminate;
mod timers;
mod tool_servers;
mod versions;
mod watchers;
mod worker_dial;
mod worker_link;

pub use crate::error::HubError;
pub use crate::hub::UpdateFeed;
pub use crate::run::{Ended, HubConfig, run};
pub use crate::timers::Timers;
pub use crate::watchers::Watchers;
pub use crate::worker_dial::EndpointPorts;
pub use dialing::Relays;
pub use github::GithubConfig;
#[cfg(any(test, feature = "testing"))]
pub use github::{
    Answer as GithubAnswer, Gate as GithubGate, Installed as GithubInstalled,
    PullRequestState as GithubPullRequestState, PullRequests as GithubPullRequests, Repositories as GithubRepositories,
    Script as GithubScript, StandIn as GithubStandIn,
};
#[cfg(any(test, feature = "testing"))]
pub use tool_sign_in::{
    Asks as ToolServerAsks, AuthorizationPage as ToolServerPage, Gate as ToolServerGate, Person as ToolServerPerson,
    Refreshing as ToolServerRefreshing, Registers as ToolServerRegisters, SaysAllowed as ToolServerSaysAllowed,
    Script as ToolServerScript, StandIn as ToolServerStandIn, Wants as ToolServerWants,
};

/// The names the hub picks a new workspace's from, so a test can have git hold every one.
#[cfg(any(test, feature = "testing"))]
#[must_use]
pub fn workspace_names() -> &'static [&'static str] {
    names::NAMES
}

mod remote;
