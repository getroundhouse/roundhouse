//! Reads share a single set of inputs and results between the MCP versions.
mod calls;
mod chats;
mod diagnostics;
mod files;
mod input;
mod models;
mod pages;
mod projects;
mod schemas;
mod search;
mod sections;
mod telemetry;
mod transcript;
mod values;
mod workspaces;
pub(super) use calls::{Read, definitions};
#[cfg(test)]
mod tests;
