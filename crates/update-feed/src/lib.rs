//! The update feed, its signature, the floors a release says in it beyond what Velopack reads, the record of a hub's
//! archive, and the list of providers. It does no IO, so the app, a hub and the tools share it.

mod feed;
#[cfg(any(test, feature = "testing"))]
pub mod fixture;
mod floor;
mod hub_record;
mod providers;
mod signature;
#[cfg(test)]
mod tests;

pub use feed::{Archive, BadChecksum, BadVersion, Feed, HubRelease, Release, Running, Stranded, is_release};
pub use floor::{FLOOR, FLOORS, Floor, Floors};
pub use hub_record::{Archives, BadRecord, HubRecord, hub_channel_for};
pub use providers::{BadProviders, Providers, PublishedProvider, names_a_file};
pub use signature::{HUB_CHANNEL, KEY, URL, Unsigned, UpdateFeedKey};
