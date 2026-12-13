//! The step after the workflow signs: uploads what the run made, and the feed last, so apps only read a feed whose
//! packages are there.

use anyhow::Context as _;

use super::bridge::bridged;
use super::feed::{HUB, assets_of, file_matches, file_name, files_of, is_full, version_of};
use super::json::Json;
use super::record::signed_record;
use super::run::{Run, put_pair, read_pair, reads_back};
use crate::store::Store;

/// Uploads the new packages, the hub's archive with its signed record, and what people download, then the signed
/// feed, reads the feed back, then the older channel's feed, if `bridge` wrote one, and then deletes the packages that
/// left the feed. A hub's archive and its record stay.
pub(crate) fn upload(store: &dyn Store, run: &Run, version: &str) -> anyhow::Result<()> {
    let feed = run.channel.feed();
    let pair = read_pair(&run.feed(), &feed)?.filter(|pair| run.matches(pair));
    let pair = pair.context("the feed to publish isn't signed with the app's key")?;
    let before = match read_pair(&run.base(), &feed)? {
        Some(base) => assets_of(&base.file)?,
        None => Vec::new(),
    };
    let after = assets_of(&pair.file)?;
    let added = added(&before, &after, version)?;
    let older = bridged(run, version, &pair.file)?;
    let hub_record = signed_record(run, version, &pair.file)?;
    put_files(store, run, &added)?;
    if let Some((name, _)) = &hub_record {
        put_pair(store, name, &run.feed(), name)?;
    }
    put_pair(store, &format!("staging/{feed}"), &run.feed(), &feed)?;
    put_pair(store, &feed, &run.feed(), &feed)?;
    anyhow::ensure!(reads_back(store, &feed, &pair)?, "the published feed doesn't read back as what was signed");
    // After this channel's feed, which apps on it read for the release before. A run that stops before this leaves the
    // older channel on the release before, until the next one.
    if let Some((name, older)) = &older {
        put_pair(store, name, &run.bridge(), name)?;
        anyhow::ensure!(reads_back(store, name, older)?, "{name} doesn't read back as what was signed");
    }
    // Only packages. A hub's archive and its record stay, for as long as a hub of that release may start a machine.
    for asset in &before {
        let name = file_name(asset)?;
        if !lists(&after, name)? {
            store.delete(name)?;
        }
    }
    Ok(())
}

/// Whether `assets` has a package called `name`.
fn lists(assets: &[Json], name: &str) -> anyhow::Result<bool> {
    for asset in assets {
        if file_name(asset)? == name {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The packages `after` adds to `before`, once they're `version`'s, with its full package, and nothing else changed.
fn added<'a>(before: &[Json], after: &'a [Json], version: &str) -> anyhow::Result<Vec<&'a Json>> {
    let (mut added, mut only_this, mut unchanged) = (Vec::new(), true, true);
    for asset in after {
        let name = file_name(asset)?;
        let mut was = None;
        for published in before {
            // As the last of a name, should a feed ever list one twice.
            if file_name(published)? == name {
                was = Some(published);
            }
        }
        match was {
            Some(was) => unchanged &= was == asset,
            None => {
                only_this &= version_of(asset)? == version;
                added.push(asset);
            }
        }
    }
    let mut full = false;
    for asset in &added {
        full |= is_full(asset)?;
    }
    anyhow::ensure!(
        unchanged && only_this && full,
        "the feed to publish should add {version}'s packages to the published one, and change nothing else"
    );
    Ok(added)
}

/// Uploads each added package and hub archive, once it matches the signed feed, and then what people download.
fn put_files(store: &dyn Store, run: &Run, added: &[&Json]) -> anyhow::Result<()> {
    let releases = run.releases();
    for file in added.iter().copied().flat_map(files_of) {
        let name = file_name(file)?;
        let path = releases.join(name);
        anyhow::ensure!(file_matches(&path, file)?, "{} doesn't match the signed feed", path.display());
        store.put(name, &path, "application/octet-stream")?;
    }
    for (name, content_type) in run.channel.downloads() {
        store.put(&name, &releases.join(&name), content_type)?;
    }
    for hub in added.iter().filter_map(|asset| asset.get(HUB)) {
        store.put(&run.channel.hub_download(), &releases.join(file_name(hub)?), "application/gzip")?;
    }
    Ok(())
}
