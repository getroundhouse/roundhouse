//! Independent calls and subscription feeds on an established connection. Each peer handles its own admission
//! before handing streams to this crate.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod feeds;
mod rpc;

pub use rpc::{Calls, serve, serve_with};
