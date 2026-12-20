//! The servers go in a file given to `--mcp-config`, which keeps the token off the CLI's command line, where any
//! process on the machine can read it.

#[cfg(test)]
use std::fs::File;

#[cfg(test)]
use crate::{HubToolServer, ToolServers};

#[cfg(test)]
mod tests;

mod configuration;
pub(super) use configuration::{TAKES_TASKS, args, forget};
