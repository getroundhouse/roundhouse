//! The hub's calls to GitHub. Each has a time limit, so a GitHub that doesn't answer fails only the call that made it,
//! and none is made while holding a lock another request waits on.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
use protocol::client::ErrorCode;
#[cfg(test)]
use protocol::model::GithubToken;

#[cfg(test)]
mod tests;

mod apps;
pub use apps::{GithubAppKey, Installation, MadeApp, Minted, manifest};
mod client;
pub use client::{ASK_WITHIN, Github, NotRead, TokenOwner};
mod config;
pub use config::GithubConfig;
mod device_flow;
pub use device_flow::{Approval, DeviceCode, GithubRefreshToken, Granted, Renewal};
mod expiration;
mod profile;
pub use profile::GithubProfile;
mod pull_requests;
pub use pull_requests::{
    BRANCHES_A_QUERY, Checks, FacetsRead, Headed, HeadsAsk, HeadsRead, HeadsUnread, Leaving, PullFacets, PullRead,
    PullRequestsAsk, PullRequestsRead, Pulls, RateLimit, ReportedCheck, Rules, RulesRead, StackMembership, SummaryRead,
    Unread, open_below,
};
mod reach;
mod references;
mod repositories;
#[cfg(test)]
use expiration::ends_at_ms;
pub use reach::PushAnswer;
pub use references::ReferencesRead;
pub use repositories::{Owner, RepositoriesRead, RepositoryAnswer, RepositoryAsk, RepositoryFound, Seen, SeenPage};
#[cfg(any(test, feature = "testing"))]
mod stand_in;
#[cfg(any(test, feature = "testing"))]
pub use stand_in::{
    Answer, Gate, Installed, PullRequestState, PullRequests, References, Repositories, Script, StandIn,
};
