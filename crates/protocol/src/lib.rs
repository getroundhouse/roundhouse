//! No IO and no async runtime, so everything can depend on this crate.
//!
//! Client 7, Worker 7 and Provider 2 use rRPC. Each profile supplies the application name and version.
//! Iroh selects the full identifier during the handshake. A provider checks it in the stdio preface.
//!
//! The JSON protocols use Hello to agree on a version, as [`versions`] describes. Client 6 can carry
//! control requests and records alongside a [Client 7 connection](dialing::ClientProtocol).
//! A [`preflight`] stream carries a single question and answer with its own version and no Hello.
//!
//! Compatible additions can keep the same version. JSON readers ignore unknown fields and decode unknown variants
//! as `Unknown`. A hub, worker or provider answers a request it doesn't know or can't read with
//! [`client::ErrorCode::Unsupported`].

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
