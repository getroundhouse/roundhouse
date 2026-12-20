//! The step after the workflow signs: uploads what the run made, and the feed last, so apps only read a feed whose
//! packages are there.

use std::fs;

use anyhow::Context as _;
use rayon::prelude::*;
use serde_json::Value;

use super::bridge::bridged;
use super::feed::{archives_of, assets_of, file_name, is_full, matches_bytes, version_of};
use super::record::signed_record;
use super::run::Run;
use crate::signed::read_pair;
use crate::store::Store;

/// Uploads the new packages, the archives with their signed record, and what people download, then the signed
/// feed, reads the feed back, then the older channel's feed, if `bridge` wrote one, and then deletes the packages that
/// left the feed. Archives and signed records stay.
pub(crate) fn upload(store: &dyn Store, run: &Run, version: &str) -> anyhow::Result<()> {
    let feed = run.target.feed();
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
    if let Some((name, record)) = hub_record {
        let hub = run.target.plan(version).hub.context("this target publishes no hub")?;
        // The download inherits the uploaded archive's content type and cache policy.
        let (download, signed) =
            rayon::join(|| store.copy(&hub.archive.file, &hub.download), || record.put(store, &name));
        download?;
        signed?;
    }
    pair.publish(store, &feed)?;
    // After this channel's feed, which apps on it read for the release before. A run that stops before this leaves the
    // older channel on the release before, until the next one.
    if let Some((name, older)) = &older {
        older.put(store, name)?;
        anyhow::ensure!(older.reads_back(store, name)?, "{name} doesn't read back as what was signed");
    }
    // Only packages. Archives and signed records stay, for as long as a hub of that release may start a machine.
    before.par_iter().try_for_each(|asset| {
        let name = file_name(asset)?;
        if !lists(&after, name)? {
            store.delete(name)?;
        }
        Ok(())
    })
}

/// Whether `assets` has a package called `name`.
fn lists(assets: &[Value], name: &str) -> anyhow::Result<bool> {
    for asset in assets {
        if file_name(asset)? == name {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The packages `after` adds to `before`, once they're `version`'s, with its full package, and nothing else changed.
fn added<'a>(before: &[Value], after: &'a [Value], version: &str) -> anyhow::Result<Vec<&'a Value>> {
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
        if let Some(was) = was {
            unchanged &= was == asset;
        } else {
            only_this &= version_of(asset)? == version;
            added.push(asset);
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

/// Each file goes up once. For a file the feed lists, send the very bytes checked against it.
fn put_files(store: &dyn Store, run: &Run, added: &[&Value]) -> anyhow::Result<()> {
    let releases = run.releases();
    let mut uploads = Vec::new();
    for asset in added {
        uploads.push((file_name(asset)?, "application/octet-stream", Some(*asset)));
        for (_, archive) in archives_of(asset) {
            uploads.push((file_name(archive)?, "application/gzip", Some(archive)));
        }
    }
    let downloads = run.target.downloads();
    uploads.extend(downloads.iter().map(|download| (download.file.as_str(), download.content_type, None)));
    uploads.into_par_iter().try_for_each(|(name, kind, listed)| {
        let path = releases.join(name);
        let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        if let Some(file) = listed {
            anyhow::ensure!(matches_bytes(&data, file)?, "{} doesn't match the signed feed", path.display());
        }
        store.put(name, data, kind)
    })
}
