//! No IO and no async runtime, so everything can depend on this crate.
//!
//! Hello can enable numbered CBOR for Projects on separate iroh streams. Other messages use JSON over the iroh stream a
//! client or a worker dials its hub on, and stdio between hub and provider.
//! Each of these protocols has a version, and both sides say hello first and use the newest version they both speak, as
//! [`versions`] works out. Fields, enum variants and requests can all be added without a version bump, because unknown
//! fields are ignored, unknown variants decode as `Unknown`, and a hub, a worker or a provider answers a
//! request it doesn't know, or can't read, with [`client::ErrorCode::Unsupported`]. A bump means a real break. A stream
//! opened for [`preflight`] carries a single question and answer, with no hello, and its own version.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod attachment;
mod base64_bytes;
mod build;
pub mod capability;
pub mod checksum;
pub mod client;
mod client_key_files;
pub mod client_to_hub;
pub mod dialing;
pub mod event;
pub mod find;
#[cfg(any(test, feature = "testing"))]
pub mod fixtures;
pub mod frame;
mod hub_copies;
pub mod link;
pub mod markdown_path;
pub mod mcp;
pub mod model;
pub mod pairing;
pub mod paths;
pub mod preflight;
pub mod prompt;
pub mod provider;
pub mod rpc;
mod service_builds;
pub mod short_text;
mod skipped;
pub mod tail;
pub mod terminal;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod versions;
pub mod words;
pub mod worker;

pub use build::{Build, StampedBuild};
