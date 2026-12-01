//! What a client dials a hub over iroh with: its endpoint, its key, and the frames a connection says before the client
//! protocol. `dialing` holds the rest of how clients and workers dial a hub, which keeps files, and re-exports this. It's
//! apart so a phone, which keeps no file of the hub's, and links nothing that opens one, builds only this, as
//! `docs/principles/parts.md` has a phone start no process and keep no file of a hub's.

pub mod address_file;
mod client_endpoint;
mod client_key;
mod error;
mod frames;
mod transport;

/// What the hub closes a connection with when its client isn't on its list, as QUIC's application error code, which the
/// client reads in why its connection closed.
pub const NOT_LISTED: u32 = 2;

pub use client_endpoint::{ClientEndpoint, Dialed};
pub use client_key::ClientKey;
pub use error::DialError;
pub use frames::{read_frame, write_frame};
pub use iroh::endpoint::{Connection, ConnectionError, Incoming, RecvStream, SendStream};
pub use transport::no_relay_transport;
