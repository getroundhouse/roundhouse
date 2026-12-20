//! A client's connection to a hub over iroh, as the blocking stream `client-core` reads and writes, and a device's
//! pairing with a hub elsewhere. It's apart from `client-core`, which has no async runtime, and from `local-hub`, which
//! a phone doesn't link, since it starts hubs.

mod channel;
mod discovery;
mod paired;
mod v7;
mod wire;

pub use channel::Channel;
pub use paired::{PairedHub, connect, pair, refused_or_unreached, where_it_is};
pub use v7::{PairedV7, connect_v7, start_v7};
pub use wire::{block_on, wire};
