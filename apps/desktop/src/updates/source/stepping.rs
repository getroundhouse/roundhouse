use std::collections::HashSet;

use update_feed::{Feed, Running};
use velopack::VelopackAssetFeed;

/// Velopack takes the newest release that can migrate the database and take over the workers. A release
/// may explicitly retire the previous worker protocol. Keep each intermediate step selectable even then.
pub(crate) fn only_taking_over(
    mut releases: VelopackAssetFeed,
    feed: &Feed,
    running: Running<'_>,
) -> VelopackAssetFeed {
    let taken: HashSet<&str> = feed.taking_over(running).map(|release| release.version).collect();
    releases.Assets.retain(|package| taken.contains(package.Version.as_str()));
    releases
}
