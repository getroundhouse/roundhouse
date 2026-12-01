//! The update feed, its signature, and the floors a release says in it beyond what Velopack reads. It does no IO, so
//! the app, a hub and the tools share it.

mod feed;
#[cfg(any(test, feature = "testing"))]
pub mod fixture;
mod floor;
mod signature;
#[cfg(test)]
mod tests;

pub use feed::{BadChecksum, BadVersion, Feed, HubArchive, HubRelease, Release, Running, Stranded, is_release};
pub use floor::{FLOOR, FLOORS, Floor, Floors};
pub use signature::{HUB_CHANNEL, KEY, URL, Unsigned, UpdateFeedKey};
