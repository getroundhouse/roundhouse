//! The first step: reads the published feed, once its signature matches, for the steps after to build on.

use std::{fmt, fs};

use anyhow::Context as _;
use rayon::prelude::*;
use serde_json::Value;

use super::feed::{
    assets_of, file_name, files_of, matches_bytes, newest_full, newest_of, of_version, parse_version, size_of,
};
use super::run::{Run, published};
use crate::signed::{Signed, write, write_pair};
use crate::store::Store;

/// What a run found of its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// A run published it already, and apps get that feed.
    Published,
    /// It's newer than every published release, and the run's folder is ready for vpk.
    New,
}

impl fmt::Display for Found {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Found::Published => "published",
            Found::New => "new",
        })
    }
}

/// Reads the published feed and checks its signature. If it lists `version`, a run already published it, and this
/// makes sure apps get that feed. Otherwise it refuses a `version` that isn't newer than every published release,
/// which no app would take, and puts the feed in the run's `base`, and in `releases` with its newest full package,
/// checked against it, for vpk to make a delta from.
pub(crate) fn prepare(store: &dyn Store, run: &Run, version: &str) -> anyhow::Result<Found> {
    let this = parse_version(version)?;
    anyhow::ensure!(
        ![run.base(), run.feed(), run.releases()].iter().any(|folder| folder.exists()),
        "{} has files from an earlier run, so start from an empty directory",
        run.dir.display()
    );
    let feed = run.channel.feed();
    let (base, seeded) = base_of(store, run)?;
    let assets = match &base {
        Some(base) => assets_of(&base.file)?,
        None => Vec::new(),
    };
    if let Some(base) = &base
        && !seeded
    {
        let listed = of_version(&assets, version)?;
        if !listed.is_empty() {
            // A run published it and stopped before it finished, maybe with the feed only under staging/.
            return already_published(store, run, base, &listed);
        }
    }
    // Before the job builds anything, where vpk checks only after a build.
    anyhow::ensure!(
        assets.is_empty() || Some(this) > newest_of(&assets)?,
        "{version} isn't newer than every published release, so no app would take it"
    );
    fs::create_dir_all(run.releases()).with_context(|| format!("making {}", run.releases().display()))?;
    let Some(base) = base else { return Ok(Found::New) };
    write_pair(&run.base(), &feed, &base)?;
    // vpk would make a delta from the older channel's newest package, which an app on it never takes, since the older
    // channel's feed lists only full packages, and an app on this one is past it.
    if seeded {
        return Ok(Found::New);
    }
    write(&run.releases().join(&feed), &base.file)?;
    if let Some(latest) = newest_full(&assets)? {
        let name = file_name(latest)?;
        let package =
            store.get(name)?.with_context(|| format!("the newest full package, {name}, isn't in the bucket"))?;
        anyhow::ensure!(matches_bytes(&package, latest)?, "{name} in the bucket doesn't match the feed");
        write(&run.releases().join(name), &package)?;
    }
    Ok(Found::New)
}

/// The feed to build on, and whether it's the feed of the channel this one took over from. A channel that took over
/// from another starts from that one's feed, so the releases it keeps for apps to step to carry over. Only once
/// nothing is published, so a feed that doesn't match its signature is still refused.
fn base_of(store: &dyn Store, run: &Run) -> anyhow::Result<(Option<Signed>, bool)> {
    if let Some(base) = published(store, run, &run.channel.feed())? {
        return Ok((Some(base), false));
    }
    let Some(older) = run.channel.older_feed() else { return Ok((None, false)) };
    let base = published(store, run, &older)?;
    let seeded = base.is_some();
    Ok((base, seeded))
}

/// Makes sure apps get the feed that lists this run's release, and that the bucket has each file it lists for it.
fn already_published(store: &dyn Store, run: &Run, base: &Signed, this_release_s: &[&Value]) -> anyhow::Result<Found> {
    let feed = run.channel.feed();
    write_pair(&run.feed(), &feed, base)?;
    this_release_s.par_iter().copied().flat_map(files_of).try_for_each(|file| -> anyhow::Result<()> {
        let name = file_name(file)?;
        anyhow::ensure!(
            store.size(name)? == Some(size_of(file)?),
            "{name} is published in the feed but missing from the bucket"
        );
        Ok(())
    })?;
    if !base.reads_back(store, &feed)? {
        base.put(store, &feed)?;
    }
    Ok(Found::Published)
}
