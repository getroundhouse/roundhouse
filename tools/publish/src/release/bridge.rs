//! The feed of the channel this one took over from, which an app or a hub from before the change still reads. Each
//! release signs it too.

use std::fs;
use std::path::PathBuf;

use anyhow::Context as _;
use serde_json::Value;

use super::feed::{assets_of, feed_of, full_of, is_full, order_of, version_of};
use super::floors::stepped_to;
use super::run::Run;
use crate::signed::{Signed, read_pair, write};

/// What the older channel's feed offers, as `feed` has it: `version`'s full package and each release's that apps
/// step to, which an app with older workers at work takes first. Only full packages, since a delta starts from the
/// release before it in this channel, not the app's.
fn offered_on_older(feed: &[u8], version: &str) -> anyhow::Result<Vec<Value>> {
    let assets = assets_of(feed)?;
    anyhow::ensure!(
        full_of(&assets, version)?.len() == 1,
        "the feed to publish doesn't list one full package for {version}"
    );
    let steps = stepped_to(&assets)?;
    let mut offered = Vec::new();
    for asset in assets {
        if is_full(&asset)? && (version_of(&asset)? == version || steps.contains(&order_of(&asset)?)) {
            offered.push(asset);
        }
    }
    Ok(offered)
}

/// For a channel that took over from an older one, writes the older channel's feed to sign, listing only the full
/// package of `version` the feed `merge` wrote has and the full packages that feed keeps for apps to step to, and
/// returns its path. `None` for any other channel.
pub(crate) fn bridge(run: &Run, version: &str) -> anyhow::Result<Option<PathBuf>> {
    let Some(older) = run.channel.older_feed() else { return Ok(None) };
    let feed = run.feed().join(run.channel.feed());
    let feed = fs::read(&feed).with_context(|| format!("reading the feed to publish, {}", feed.display()))?;
    let path = run.bridge().join(older);
    write(&path, &feed_of(offered_on_older(&feed, version)?)?)?;
    Ok(Some(path))
}

/// The older channel's feed that `bridge` wrote, by its name and with its signature, once it's signed and offers
/// exactly what `offered_on_older` takes from `feed`. `None` if it wrote none. What the older channel's feed held
/// before isn't kept, or read.
pub(crate) fn bridged(run: &Run, version: &str, feed: &[u8]) -> anyhow::Result<Option<(String, Signed)>> {
    let Some(name) = run.channel.older_feed() else { return Ok(None) };
    let Some(older) = read_pair(&run.bridge(), &name)? else { return Ok(None) };
    anyhow::ensure!(run.matches(&older), "{name} isn't signed with the app's key");
    anyhow::ensure!(
        assets_of(&older.file)? == offered_on_older(feed, version)?,
        "{name} should offer only {version}'s full package, and the ones apps step to, as the signed feed has them"
    );
    Ok(Some((name, older)))
}

/// The older channel's feed this run wrote, by its name, whether or not it's signed. `None` if it wrote none, as a
/// run that found its version published already didn't.
pub(crate) fn written(run: &Run) -> anyhow::Result<Option<(String, Signed)>> {
    let Some(name) = run.channel.older_feed() else { return Ok(None) };
    Ok(read_pair(&run.bridge(), &name)?.map(|older| (name, older)))
}
