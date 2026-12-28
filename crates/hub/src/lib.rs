//! A hub owns state and serves the platform API. It doesn't do the work itself: workers do, and
//! providers say where they run.

#![warn(clippy::wildcard_enum_match_arm)]
// Proving a request's future is `Send` recurses through iroh's futures, deeper than the default 128 allows.
#![recursion_limit = "256"]

mod attachment_files;
mod browser_sessions;
mod cache_file;
mod calls;
mod child_process;
mod clock;
mod error;
mod frames;
mod gh;
mod github_cache;
mod github_logins;
mod hub;
mod incoming;
mod jobs;
mod lasting;
pub mod lifecycle;
mod local_storage;
mod login_files;
mod logins;
mod machine_environment;
mod names;
mod pasted_token;
mod provider_link;
mod provider_set;
mod published_providers;
mod published_workers;
mod retries;
mod run;
pub mod scheduling;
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
mod worker_link;

pub use github::GithubConfig;
#[cfg(any(test, feature = "testing"))]
pub use github::{
    Answer as GithubAnswer, Gate as GithubGate, Installed as GithubInstalled,
    PullRequestState as GithubPullRequestState, PullRequests as GithubPullRequests, Repositories as GithubRepositories,
    Script as GithubScript, StandIn as GithubStandIn,
};
pub use hub_endpoint::Relays;
#[cfg(any(test, feature = "testing"))]
pub use tool_sign_in::{
    Asks as ToolServerAsks, AuthorizationPage as ToolServerPage, Gate as ToolServerGate, Person as ToolServerPerson,
    Refreshing as ToolServerRefreshing, Registers as ToolServerRegisters, SaysAllowed as ToolServerSaysAllowed,
    Script as ToolServerScript, StandIn as ToolServerStandIn, Wants as ToolServerWants,
};

pub use crate::attachment_files::{AttachmentsInMemory, FileFor};
pub use crate::browser_sessions::{BrowserBuilds, HubChrome};
pub use crate::clock::Clock;
pub use crate::error::HubError;
pub use crate::gh::{Gh, GhRead, GhTokens, GhUnread};
#[cfg(any(test, feature = "testing"))]
pub use crate::hub::PreflightStandIn;
pub use crate::hub::{
    AgentOffer, FilesInMemory, Hub, InMemoryHub, ModelSource, PreflightAnswer, UpdateFeed, WorkerLinkV7,
};
pub use crate::incoming::{EndpointPorts, InMemoryDial, serve_stream};
pub use crate::login_files::SecretsInMemory;
pub use crate::published_workers::ReleasedHubs;
pub use crate::remote::{ClientListInMemory, PairingHost};
pub use crate::run::{Ended, HubConfig, ProcessMetrics, run};
#[cfg(feature = "testing")]
pub use crate::server::seven::{SevenAction, SevenCloser, SevenPause, SevenSession};
pub use crate::ssh::Ssh;
pub use crate::timers::Timers;
pub use crate::watchers::Watchers;

#[cfg(any(test, feature = "testing"))]
#[must_use]
pub fn workspace_names() -> &'static [&'static str] {
    names::NAMES
}

mod remote;
