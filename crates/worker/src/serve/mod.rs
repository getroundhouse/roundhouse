//! The worker's main loop: what it serves a hub on a connection, and what it keeps between connections.

mod agent;
mod connection;
mod dialing;
mod given_servers;
mod hello;
mod holding;
mod memory;
mod moves;
mod outbox;
mod pictures;
mod scripts;
mod server_icons;
mod shutdown;
mod temporary;
#[cfg(test)]
mod tests;
mod tool_reports;
mod v7;
mod worktrees;

pub use dialing::{DialFailed, serve_dialing};
pub(crate) use outbox::{HubConnection, Outbox, Outgoing};
pub use v7::{HubLinkV7, WorkerToolsV7, serve_dialing_v7};

mod worker;

use hello::hello;
pub use worker::{Config, serve};
use worker::{RunningAgent, State, Worker, handle};
