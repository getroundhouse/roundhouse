//! Types shared by clients, hubs, workers and provider adapters. No IO and no async runtime, so everything can
//! depend on this crate, including a future mobile client.
//!
//! The wire format is newline-delimited JSON over any byte stream: between client and hub, a Unix socket, a named pipe
//! on Windows, or TLS to a paired hub, the stream a worker dials its hub on, and stdio between hub and provider
//! adapter. Each of these protocols has a version of its own, and both sides say hello first and use the newest
//! version they both speak, as [`versions`] works out. Fields, enum variants and requests can all be added without a
//! version bump, because unknown fields are ignored, unknown variants decode as `Unknown`, and a hub, a worker or a
//! provider adapter answers a request it doesn't know, or can't read, with [`client::ErrorCode::Unsupported`]. A bump
//! means a real break. A stream opened for [`preflight`] carries a single question and answer, with no hello, and a
//! version of its own.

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
