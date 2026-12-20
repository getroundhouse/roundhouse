//! A client draws kinds of call, as the agent's adapter typed them, and never reads an agent's names for its tools.

pub mod agent;
mod browser;
mod command;
mod failure;
pub mod files;
mod mcp;
mod other;
mod plain;
mod returned;
mod search;
pub mod subagents;
pub mod web;

pub use agent::Agent;
pub use browser::Browser;
pub use command::{Command, Only, UNDESCRIBED};
pub use failure::{Ending, Failure, ResultForm};
pub use files::{EditFile, ReadFile, WriteFile};
pub use mcp::McpOutput;
pub use other::{Other, tool_name};
pub use returned::{Returned, in_the_background};
pub use search::{FileLines, Found, Looks, Search};
pub use subagents::ToSubagents;
pub use web::{Fetch, Link, Results, WebSearch};

#[cfg(test)]
mod tests;

mod directed;
mod recorded;
pub use directed::{Action, ProposalReply};
pub mod typed;
pub use recorded::{Recorded, ToolCall, count, first_line};
use recorded::{description, main_input};
