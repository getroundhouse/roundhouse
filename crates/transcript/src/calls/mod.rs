//! Read the kinds of call recorded by each adapter, independently of the agent's tool names.

pub mod agent;
mod answer;
mod browser;
pub mod command;
#[cfg(feature = "find")]
pub mod diff;
mod failure;
pub mod files;
mod labels;
pub mod lines;
mod mcp;
mod other;
#[cfg(feature = "find")]
pub mod patch;
mod plain;
mod receipts;
mod remote_command;
pub mod repeated;
mod returned;
mod search;
pub mod subagents;
pub mod typed;
pub mod web;

pub use answer::{Answer, Outcome, Prepared, said, shows_output};
pub use browser::Browser;
pub use command::UNDESCRIBED;
pub use failure::Failure;
pub use labels::{count, first_line, json};
use labels::{description, main_input};
pub use mcp::McpOutput;
pub use other::{Other, tool_name};
pub use receipts::{ProposalReply, proposal_reply, shown_by_another_item};
pub use remote_command::{CommandCall, command_told};
pub use returned::in_the_background;
pub use search::{FileLines, Found, Looks, listed, numbered};
pub use web::Results;

#[cfg(test)]
mod tests;
