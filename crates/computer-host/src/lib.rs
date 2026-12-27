//! Runs commands for a hub on a connected computer. See `docs/decisions/hub-calls-the-desktop.md`.

#![warn(clippy::wildcard_enum_match_arm)]

mod commands;
mod host;
mod table;

pub use commands::Commands;
pub use host::Host;
use table::{Cancelled, StatusFeed, Table};
