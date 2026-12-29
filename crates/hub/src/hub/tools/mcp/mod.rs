//! The built-in `roundhouse` server. A worker supplies the authenticated session and relays the HTTP reply.
use protocol::mcp::{Called, Code, RpcError, call_of};

mod caller;
mod computers;
mod configure;
mod controls;
mod diff_comments;
mod files;
mod follows;
mod hub;
mod instructions;
mod messages;
mod project;
mod proposals;
mod pull_request;
mod pull_requests;
mod questions;
mod reads;
mod review;
mod roundhouse;
mod schema;
mod selection;
#[cfg(test)]
mod tests;
mod values;
mod wait;
mod wire;
mod workspaces;

use caller::{Caller, key_of};
pub(in crate::hub) use wire::answer;
