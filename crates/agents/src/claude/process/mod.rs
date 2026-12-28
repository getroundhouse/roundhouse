//! `docs/reference/claude-cli.md` has every behavior of the CLI relied on here, with the version each was read from.

#[cfg(test)]
use std::path::PathBuf;

#[cfg(test)]
use protocol::worker::AgentSpec;

#[cfg(test)]
use crate::AgentError;

mod asking;
mod capture;
mod compact;
mod context;
mod covering;
mod execution;
mod given;
mod handoff;
mod history;
mod instructions;
mod launch;
mod lifecycle;
mod output;
mod plan;
mod prompt;
mod reconnect;
mod recovery;
mod run_files;
mod startup;
mod supervise;
#[cfg(test)]
mod tests;
mod tools;
mod usage;
mod verified_launch;

pub use launch::{PARENT_SESSION_ENV, build_args};
pub(super) use launch::{resolve_binary, start};
pub(super) use prompt::{image_block, user_line_saying};
use supervise::supervise;
use verified_launch::launch;

mod running;

pub(super) use running::ClaudeProcess;
#[cfg(test)]
use running::refused;
#[cfg(any(test, feature = "testing"))]
pub use running::spawn_tapped;
use running::{Shared, ask, control, write_line, write_to};
pub use running::{spawn, spawn_at};

use crate::tap::{self, Tap};
