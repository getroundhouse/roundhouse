//! A client's connection to a hub over iroh, as the blocking stream `client-core` reads and writes, and a device's
//! pairing with a hub elsewhere. It's apart from `local-hub`, which a phone doesn't link, since it starts hubs.

mod channel;
mod discovery;
mod paired;
mod runtime;
mod v7;
mod wire;

pub use channel::Channel;
pub use paired::{PairedHub, connect, connect_as, pair, refused_or_unreached, where_it_is};
pub use runtime::{ClientRuntime, block_on};
pub use v7::{PairedV7, connect_v7, start_v7};
pub use wire::wire;
