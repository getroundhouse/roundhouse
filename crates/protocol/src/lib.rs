//! No IO and no async runtime, so everything can depend on this crate.
//!
//! Iroh selects a [client protocol](dialing::ClientProtocol) during the handshake. The [recovery service](client::admin_v1)
//! uses plain binary rRPC and needs no Hello. On an application connection, Hello can enable numbered CBOR for Projects
//! on separate streams. Legacy recovery requests also work before Hello.
//!
//! Clients and workers use JSON on the control stream to the hub. Providers use JSON over stdio. Their application
//! protocols use Hello to agree on a version, as [`versions`] describes. A [`preflight`] stream carries a single
//! question and answer with its own version and no Hello.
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
