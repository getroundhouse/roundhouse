//! What a client dials a hub over iroh with: its endpoint, its key, and the frames a connection says before the client
//! protocol. It's apart from `dialing` so a phone, which keeps no file of a hub's, links nothing of `private-files`,
//! which `tools/policy` bars from it, as `docs/principles/parts.md` says.

pub mod address_file;
mod client_endpoint;
mod client_key;
mod error;
mod frames;
mod transport;

/// What the hub closes a connection with when its client isn't on its list, as QUIC's application error code.
pub const NOT_LISTED: u32 = 2;

/// Whether `error` is the hub closing a connection because the client's key isn't listed, at any point in its life.
#[must_use]
pub fn not_listed(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(closed) if closed.error_code == NOT_LISTED.into())
}

pub use client_endpoint::{ClientEndpoint, Closer, Dialed, PairedEndpoint, Route};
pub use client_key::ClientKey;
pub use error::DialError;
pub use frames::{read_frame, write_frame};
pub use iroh::endpoint::{Connection, ConnectionError, Incoming, RecvStream, SendStream};
pub use transport::no_relay_transport;
