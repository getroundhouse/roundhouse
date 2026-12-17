//! The key and endpoints a device uses to pair with a hub and connect to it. The device supplies the key,
//! so a phone can use its Keychain and needn't link the hub's private file handling.

#![warn(clippy::wildcard_enum_match_arm)]

mod client_endpoint;
mod client_key;
mod error;
mod nearby;
mod pairings;
mod searches;

pub use client_endpoint::{ClientEndpoint, Closer, Dialed, Negotiated, Offer, PairedEndpoint, Route, Selected};
pub use client_key::{ClientKey, DiscoveryKeys, DiscoveryUnavailable};
pub use connection_iroh::nearby::DiscoveryKey;
pub use error::{DialError, not_listed};
#[cfg(any(test, feature = "testing"))]
pub use iroh::endpoint::ConnectionError;
pub use pairings::{Pairing, Pairings};
