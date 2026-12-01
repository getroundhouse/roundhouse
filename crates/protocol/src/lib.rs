//! No IO and no async runtime, so everything can depend on this crate.
//!
//! Each protocol is newline-delimited JSON with a version of its own, and both sides say hello first and use the newest
//! version they both speak. Fields, variants and requests are added without a version bump, since unknown fields are
//! ignored, unknown variants decode as `Unknown`, and a request a peer can't read is answered with
//! [`client::ErrorCode::Unsupported`]. A bump means a real break.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod attachment;
mod base64_bytes;
mod build;
pub mod capability;
pub mod client;
mod client_key_files;
pub mod dialing;
pub mod event;
pub mod find;
#[cfg(any(test, feature = "testing"))]
pub mod fixtures;
pub mod frame;
mod hub_copies;
pub mod model;
pub mod pairing;
pub mod paths;
pub mod preflight;
pub mod prompt;
pub mod provider;
mod service_builds;
pub mod short_text;
pub mod tail;
pub mod terminal;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod versions;
pub mod worker;

pub use build::{Build, StampedBuild};
