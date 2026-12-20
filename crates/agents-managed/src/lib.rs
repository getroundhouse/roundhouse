//! Supplies the CLI an adapter runs, shared across workers without changing the machine's own installation.

#![warn(clippy::wildcard_enum_match_arm)]

mod cache;
mod install;
mod launch;
mod release;
#[cfg(test)]
mod tests;

pub use install::unpacked_digest;
pub use launch::{AgentCli, AgentClis};
pub use release::Package;
