//! Both versions share the tool catalog. Before using the Rust SDK's `rmcp::tool_router` to generate it,
//! check both versions' tests, including how a resumed agent asks after a task from an earlier worker.

#[cfg(test)]
use super::{diff_comments, follows, project, proposals, pull_request, workspaces};
#[cfg(test)]
use crate::asks::Asks;

#[cfg(test)]
mod tests;

mod called;
mod legacy;
mod roundhouse;
mod served;
mod wire;
pub(super) use called::Called;
#[cfg(test)]
use roundhouse::Tool;
pub(super) use served::Served;
#[cfg(test)]
pub(super) use wire::{Answer, VERSION};
#[cfg(test)]
use wire::{CAPABILITIES_KEY, TASKS, VERSION_KEY};
pub(super) use wire::{Code, Headers, Reply, RpcError, Said, answer};
