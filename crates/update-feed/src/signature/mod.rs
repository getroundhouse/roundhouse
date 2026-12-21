//! The signature is Ed25519 over the feed's exact bytes, as `roundhouse-publish release merge --sign` makes it: the raw
//! 64 bytes, at the same path with `.sig` appended.

mod key;
mod published;
#[cfg(test)]
mod tests;

pub use key::{Unsigned, UpdateFeedKey};
pub use published::{HUB_CHANNEL, KEY, URL};
