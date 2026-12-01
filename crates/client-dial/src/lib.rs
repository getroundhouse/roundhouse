//! A client's connection to a hub over iroh, as `docs/decisions/clients-dial-the-hub.md` says every client reaches its hub,
//! as the blocking one `client-core` reads and writes on threads that block: the runtime iroh runs on, which every link of
//! the process shares, the one stream as `Read` and `Write`, and what a device does with a hub that isn't on its machine:
//! pairing with it by the code in its link, and dialing it by its key through its relay from then on. It's apart from
//! `client-core`, which has no async runtime, and from `local-hub`, which a phone doesn't link, since it starts hubs.

mod paired;
mod wire;

pub use client_endpoint::ClientKey;
pub use paired::{PairedHub, connect, pair};
pub use wire::{Wire, block_on, wire};
