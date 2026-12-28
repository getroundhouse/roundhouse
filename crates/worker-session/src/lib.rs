//! Runs one agent per chat and reports the results of admitted commands in session order.
#![warn(clippy::wildcard_enum_match_arm)]

mod session;

#[cfg(any(test, feature = "testing"))]
pub use session::testing;
pub use session::{
    ConnectedSessions, Enrich, Enriched, HubSession, Launch, OpenSessions, PreparedChat, Reading, ServedSession,
};
