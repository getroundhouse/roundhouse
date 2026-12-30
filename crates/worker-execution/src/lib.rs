//! Runs one agent per chat and reports the results of admitted commands in chat order.
#![warn(clippy::wildcard_enum_match_arm)]

mod execution;

#[cfg(any(test, feature = "testing"))]
pub use execution::testing;
pub use execution::{
    ConnectedExecutions, Enrich, Enriched, HubExecution, Launch, OpenExecutions, PreparedChat, Reading, ServedExecution,
};
