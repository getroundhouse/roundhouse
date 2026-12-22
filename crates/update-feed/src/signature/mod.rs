//! `roundhouse-publish release merge --channel edge --sign` signs the feed's exact bytes with Ed25519.
//! The raw 64 bytes go at the same path with `.sig` appended.

mod key;
mod published;
#[cfg(test)]
mod tests;

pub use key::{Unsigned, UpdateFeedKey};
pub use published::{HUB_CHANNEL, KEY, URL};
