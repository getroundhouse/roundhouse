//! Independent calls and subscription feeds on an established connection. Each peer handles its own admission
//! before handing streams to this crate.
//!
//! Goes at client protocol 8, once no client on 6 opens JSON streams.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod feeds;
mod rpc;

pub use rpc::{Calls, serve};
