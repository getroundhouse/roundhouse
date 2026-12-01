//! The hub's calls to MCP servers: signing in to one as an OAuth client, by MCP's authorization spec of 2026-07-28,
//! and listing its tools. It keeps nothing, since the hub keeps what the calls return.

#![warn(clippy::wildcard_enum_match_arm)]

mod checking;
mod client;
pub use client::{CLIENT_DOCUMENT, ToolSignIn};
mod client_id;
pub use client_id::ClientId;
mod failure;
pub use failure::{Failure, OauthError};
mod fetch;
pub use fetch::NotFetched;
mod finding;
pub use finding::{Found, Issuer, Way};
mod messages;
mod offline_access;
mod registering;
pub use registering::{Client, Registration, TakenAs};
mod renewing;
pub use renewing::{Renewable, Renewal};
mod secrets;
pub use secrets::{AccessToken, AuthorizationCode, AuthorizationPage, RefreshToken, SignInState};
mod signing_in;
pub use signing_in::{NotARedirect, Pending, RedirectUri, Returned, SignedIn, Started};
mod token_endpoint;
pub use token_endpoint::Granted;
#[cfg(any(test, feature = "testing"))]
mod stand_in;
#[cfg(any(test, feature = "testing"))]
pub use stand_in::{
    Asked, Asks, Gate, Iss, MetadataAt, Person, Query, Refreshing, Registers, Says, SaysAllowed, Script,
    ServerMetadataAt, StandIn, Wants,
};
#[cfg(test)]
mod tests;
