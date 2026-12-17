//! Independent calls and subscription feeds on an established connection. Each peer handles its own admission
//! before handing streams to this crate.
//!
//! Goes at client protocol 8 for clients on 6. Workers also use these calls and feeds.
//! Goes at worker protocol 8 if 7 uses rRPC. Remove the crate once both protocols have dropped JSON streams.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod feeds;
mod rpc;

pub use rpc::{Calls, serve, serve_with};
